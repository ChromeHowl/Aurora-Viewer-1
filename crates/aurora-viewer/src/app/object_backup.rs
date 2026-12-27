// Original copyright notices of the code this file ports or follows, from the
// Second Life viewer and Firestorm sources (indra/):
//   newview/fsexportperms.cpp
//     Copyright (C) 2013 Cinder Biscuits
//     Authors: Cinder Biscuits
//     originally LGPL 2.1 or later
// Firestorm's changes to these sources: Copyright (C) The Phoenix Firestorm
// Project, Inc. Translated to Rust and modified by the Aurora Viewer
// contributors from October 2026 on (dates in the Git history). LGPL 2.1 code
// is distributed here under GPL-3.0-or-later.
// See NOTICE.md.

//! Object › Save as › Backup on the app's side: the linksets of the menu's
//! selection, the creator rule read again as properties and texture
//! uploaders arrive (`build/export/rights.rs`, `backup_prim`: Second Life's
//! rule on every grid), then Save as: the file dialog, the JPEG 2000 data of
//! the textures the rule lets through, and the `.oxp` written on a worker.
//! Its own steps beside the Collada, OBJ and glTF export's
//! (`object_export.rs`): a backup keeps the prims' parameters, no shape.

use super::App;
use crate::build::export::j2c::J2cFetch;
use crate::build::export::rights::{self, Context};
use crate::build::export::{backup, gather, oxp};
use crate::build::ui::backup::{Progress, Summary, WINDOW};
use crate::world::inventory::actions::ExportGrid;
use crate::world::objects::ObjKey;
use crossbeam_channel::{Receiver, TryRecvError};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// How often the window reads the rights again while it is open.
const REFRESH: Duration = Duration::from_millis(250);
/// A prim's properties are asked again after this.
const ASK_AGAIN: Duration = Duration::from_secs(10);
/// A texture whose uploader is not known by then counts as not ours.
const UPLOADER_WAIT: Duration = Duration::from_secs(15);

/// The backup's state on the app's side.
#[derive(Default)]
pub(super) struct Job {
    /// Every prim of the selection's linksets.
    prims: Vec<ObjKey>,
    /// The uploaders the textures' files name (None: nobody, or not known in
    /// time).
    uploaders: HashMap<Uuid, Option<Uuid>>,
    looking: HashMap<Uuid, Look>,
    asked: HashMap<ObjKey, Instant>,
    refreshed: Option<Instant>,
    /// To keep resident while their uploader is read (drained by the app).
    wanted: HashSet<Uuid>,
    stage: Stage,
}

/// A texture whose uploader is being read.
struct Look {
    since: Instant,
    /// Its record in the disk cache, read on a worker.
    record: Option<Receiver<Option<Uuid>>>,
}

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Choosing(Receiver<Option<PathBuf>>),
    /// The textures' data is read.
    Fetching {
        path: PathBuf,
        plan: backup::Plan,
        /// Name and description of the item that lets each texture pass.
        items: HashMap<Uuid, (String, String)>,
        fetch: Box<J2cFetch>,
    },
    Writing {
        path: PathBuf,
        reply: Receiver<Result<(), String>>,
        missing: usize,
    },
}

impl Job {
    pub(super) fn wanted_images(&mut self) -> Vec<Uuid> {
        let mut out: Vec<Uuid> = self.wanted.drain().collect();
        if let Stage::Fetching { fetch, .. } = &mut self.stage {
            out.extend(fetch.wanted_images.drain());
        }
        out
    }
}

impl App {
    /// "Save as" › Backup on the menu's prim: whole linksets, a child alone
    /// having no root to hang on.
    pub(super) fn open_object_backup(&mut self, id: Uuid) {
        let Some(idx) = self.world.objects.index_of_uuid(&id) else {
            return;
        };
        if self.object_backup.progress.is_none() {
            let selected: Vec<ObjKey> = gather::prims_of(&self.build, &self.world, idx)
                .iter()
                .filter_map(|t| t.resolve(&self.world))
                .map(|o| o.key)
                .collect();
            let prims = backup::linksets_of(&self.world, &selected);
            let name = prims
                .first()
                .and_then(|k| self.world.objects.index_of(k))
                .and_then(|i| self.world.objects.get(i))
                .and_then(|o| self.object_export_props(o.full_id))
                .map(|p| p.name)
                .unwrap_or_default();
            self.object_backup_job = Job {
                prims,
                ..Default::default()
            };
            self.object_backup.name = name;
            self.object_backup.summary = Summary::default();
            self.object_backup.notice = None;
        }
        crate::ui::widgets::open_floater(&self.egui_ctx, WINDOW, &mut self.object_backup.open);
    }

    pub(super) fn object_backup_window(&mut self, ctx: &egui::Context, p: &crate::theme::Palette) {
        if !self.object_backup.open && self.object_backup.progress.is_none() {
            return;
        }
        let now = Instant::now();
        let idle = matches!(self.object_backup_job.stage, Stage::Idle);
        if idle && self.object_backup_job.refreshed.is_none_or(|t| now.duration_since(t) >= REFRESH) {
            self.refresh_object_backup(now);
        }
        self.advance_object_backup(ctx, now);
        if self.object_backup.show(ctx, p) {
            self.object_backup_choose_file(ctx);
        } else if !self.object_backup.open && self.object_backup.progress.is_none() {
            self.object_backup_job = Job::default();
        }
    }

    /// The prims as the world holds them, and what the rule lets through.
    fn object_backup_plan(&self) -> (Vec<backup::PrimInput>, HashSet<Uuid>, backup::Plan) {
        let prims = backup::inputs(&self.world, &self.object_backup_job.prims, &|id| self.object_export_props(id));
        let assets = backup::assets(&prims);
        let cx = Context::new(self.world.agent_id, ExportGrid::SecondLife, &self.world.inventory, &assets);
        let plan = backup::plan(&cx, prims.clone(), &self.object_backup_job.uploaders);
        (prims, assets, plan)
    }

    /// The window's figures, asking what is missing for them.
    fn refresh_object_backup(&mut self, now: Instant) {
        self.object_backup_job.refreshed = Some(now);
        let (prims, assets, _) = self.object_backup_plan();
        // the properties not come yet
        let unknown: HashSet<Uuid> = prims.iter().filter(|p| p.props.is_none()).map(|p| p.id).collect();
        let ask: Vec<ObjKey> = self
            .object_backup_job
            .prims
            .iter()
            .copied()
            .filter(|key| {
                let object = self.world.objects.index_of(key).and_then(|i| self.world.objects.get(i));
                object.is_some_and(|o| unknown.contains(&o.full_id))
            })
            .collect();
        for key in ask {
            let asked = self.object_backup_job.asked.get(&key);
            if asked.is_none_or(|t| now.duration_since(*t) >= ASK_AGAIN) {
                self.object_backup_job.asked.insert(key, now);
                for command in self.build.prim_properties_query(&self.world, key) {
                    self.send(command);
                }
            }
        }
        // the uploaders of the textures no item of ours answers for
        let open: Vec<Uuid> = {
            let cx = Context::new(self.world.agent_id, ExportGrid::SecondLife, &self.world.inventory, &assets);
            let job = &self.object_backup_job;
            assets
                .iter()
                .copied()
                .filter(|id| !id.is_nil() && !job.uploaders.contains_key(id) && !rights::backup_asset_allowed(&cx, *id, None))
                .collect()
        };
        for id in open {
            self.look_for_uploader(id, now);
        }
        let (_, assets, plan) = self.object_backup_plan();
        self.object_backup.summary = Summary {
            total: prims.len(),
            allowed: plan.prims(),
            textures_total: assets.iter().filter(|id| !id.is_nil() && !backup::built_in(**id)).count(),
            textures: plan.textures.len(),
            waiting: !unknown.is_empty() || !self.object_backup_job.looking.is_empty(),
        };
    }

    /// Who uploaded the texture `id`: its file in memory says, or the record
    /// the disk cache kept of it.
    fn look_for_uploader(&mut self, id: Uuid, now: Instant) {
        use crate::ui::texture_library::texture_view::metadata;
        let source = self.scene.textures.preview_source_unnamed(&id);
        let job = &mut self.object_backup_job;
        let look = job.looking.entry(id).or_insert(Look { since: now, record: None });
        let named = match &look.record {
            Some(reply) => match reply.try_recv() {
                Ok(uploader) => Some(uploader),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(None),
            },
            // one the viewer made has no uploader
            None if source.local.is_some() || source.procedural => Some(None),
            None if !source.bytes.is_empty() => {
                let by = aurora_assets::j2k::locate_codestream(&source.bytes).and_then(|s| metadata(s).uploader);
                // (a part of the file may end before its comment)
                (by.is_some() || self.scene.textures.export_complete(&id)).then_some(by)
            }
            None if source.has_record(&id) => {
                let (tx, reply) = crossbeam_channel::bounded(1);
                look.record = Some(reply);
                self.scene.jobs.execute(move || {
                    let _ = tx.send(source.recorded(&id).and_then(|by| by.uploader));
                });
                None
            }
            None => None,
        };
        let named = named.or_else(|| (now.duration_since(look.since) > UPLOADER_WAIT).then_some(None));
        match named {
            Some(uploader) => {
                job.looking.remove(&id);
                job.uploaders.insert(id, uploader);
            }
            None => {
                job.wanted.insert(id);
            }
        }
    }

    fn object_backup_choose_file(&mut self, ctx: &egui::Context) {
        if !matches!(self.object_backup_job.stage, Stage::Idle) || self.object_backup.summary.allowed == 0 {
            return;
        }
        let name = format!("{}.oxp", rights::file_stem(&self.object_backup.name));
        let (tx, rx) = crossbeam_channel::bounded(1);
        let wake = ctx.clone();
        let spawned = std::thread::Builder::new().name("object-backup-dialog".into()).spawn(move || {
            let path = rfd::FileDialog::new()
                .set_title(aurora_i18n::tr!("object-export-backup"))
                .add_filter(aurora_i18n::tr!("object-export-backup-files"), &["oxp"])
                .set_file_name(name)
                .save_file();
            let _ = tx.send(path);
            wake.request_repaint();
        });
        if let Err(e) = spawned {
            log::warn!("object backup: no file dialog: {e}");
            return;
        }
        self.object_backup_job.stage = Stage::Choosing(rx);
        self.object_backup.progress = Some(Progress::Choosing);
        self.object_backup.notice = None;
    }

    /// The steps after the file is chosen, a little each frame.
    fn advance_object_backup(&mut self, ctx: &egui::Context, now: Instant) {
        let stage = std::mem::take(&mut self.object_backup_job.stage);
        self.object_backup_job.stage = match stage {
            Stage::Idle => Stage::Idle,
            Stage::Choosing(rx) => match rx.try_recv() {
                Ok(Some(path)) => self.object_backup_start(path),
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    self.object_backup.progress = None;
                    Stage::Idle
                }
                Err(TryRecvError::Empty) => Stage::Choosing(rx),
            },
            Stage::Fetching {
                path,
                plan,
                items,
                mut fetch,
            } => {
                fetch.poll(ctx, &mut self.scene, now);
                if fetch.done() {
                    self.object_backup.progress = Some(Progress::Writing);
                    self.object_backup_write(ctx, path, plan, items, *fetch)
                } else {
                    self.object_backup.progress = Some(Progress::Textures {
                        left: fetch.left(),
                        total: fetch.total,
                    });
                    Stage::Fetching { path, plan, items, fetch }
                }
            }
            Stage::Writing { path, reply, missing } => match reply.try_recv() {
                Ok(result) => {
                    self.object_backup_done(&path, result.map(|()| missing));
                    Stage::Idle
                }
                Err(TryRecvError::Disconnected) => {
                    self.object_backup_done(&path, Err("stopped".into()));
                    Stage::Idle
                }
                Err(TryRecvError::Empty) => Stage::Writing { path, reply, missing },
            },
        };
    }

    /// The rule read once more, now that the file is chosen.
    fn object_backup_start(&mut self, path: PathBuf) -> Stage {
        let (_, assets, plan) = self.object_backup_plan();
        if plan.prims() == 0 {
            self.object_backup_done(&path, Err("nothing the creator rule lets through".into()));
            return Stage::Idle;
        }
        let cx = Context::new(self.world.agent_id, ExportGrid::SecondLife, &self.world.inventory, &assets);
        let items = plan
            .textures
            .iter()
            .filter_map(|id| rights::backup_item(&cx, *id).map(|i| (*id, (i.name.clone(), i.desc.clone()))))
            .collect();
        log::info!(
            "object backup: {} prims in {} linksets, {} textures, {} prims left out",
            plan.prims(),
            plan.linksets.len(),
            plan.textures.len(),
            plan.left_out
        );
        let fetch = Box::new(J2cFetch::new(&plan.textures));
        Stage::Fetching { path, plan, items, fetch }
    }

    /// The file, encoded and written on a worker.
    fn object_backup_write(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        plan: backup::Plan,
        mut items: HashMap<Uuid, (String, String)>,
        fetch: J2cFetch,
    ) -> Stage {
        let missing = fetch.missing;
        let assets: Vec<oxp::Asset> = fetch
            .data
            .into_iter()
            .map(|(id, j2c)| {
                let (name, description) = items.remove(&id).unwrap_or_default();
                oxp::Asset {
                    id,
                    name,
                    description,
                    j2c,
                }
            })
            .collect();
        let author = Some(self.world.own_name())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Unknown".into());
        let meta = oxp::Meta {
            client: format!("Aurora Viewer {}", aurora_version::version()),
            date: chrono::Utc::now().format("%Y-%m-%d").to_string(),
            author,
            grid: crate::world::chat_log::grid_name(&self.settings.grid, &self.settings.custom_login_uri, self.demo),
        };
        let (tx, reply) = crossbeam_channel::bounded(1);
        let wake = ctx.clone();
        let target = path.clone();
        let spawned = std::thread::Builder::new().name("object-backup".into()).spawn(move || {
            let result = oxp::encode(&oxp::manifest(&plan, &assets, &meta)).and_then(|bytes| crate::atomic_file::write(&target, &bytes));
            let _ = tx.send(result.map_err(|e| e.to_string()));
            wake.request_repaint();
        });
        if let Err(e) = spawned {
            self.object_backup_done(&path, Err(e.to_string()));
            return Stage::Idle;
        }
        Stage::Writing { path, reply, missing }
    }

    fn object_backup_done(&mut self, path: &Path, result: Result<usize, String>) {
        use crate::world::notifications::{Data, Kind};
        self.object_backup.progress = None;
        let object = self.object_backup.name.clone();
        let file = path.display().to_string();
        let (kind, body) = match result {
            Ok(missing) => {
                log::info!("object backup: saved");
                let mut body = aurora_i18n::tr!("object-export-success", object = object.as_str(), file = file.as_str());
                if missing > 0 {
                    body.push(' ');
                    body.push_str(&aurora_i18n::tr!("object-export-textures-missing", count = missing));
                }
                self.object_backup.open = false;
                (Kind::Info, body)
            }
            Err(reason) => {
                log::warn!("object backup failed: {reason}");
                let body = aurora_i18n::tr!("object-export-failure", object = object.as_str(), file = file.as_str());
                self.object_backup.notice = Some(body.clone());
                (Kind::Alert, body)
            }
        };
        self.world
            .notifications
            .push(kind, aurora_i18n::tr!("object-export-backup").to_owned(), body, Data::None);
    }
}
