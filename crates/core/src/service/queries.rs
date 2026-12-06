//! Query and maintenance use cases of `AppService`.

use std::time::Duration;

use super::app::AppService;
use super::views::{ChildRow, DirViewModel, ErrorPage, Report, SortKey, WatchReport, WatchView};
use super::{ServiceError, WatchlistError};
use crate::accounting::estimate::{Estimate, EstimateReason};
use crate::accounting::overview::{
    DeltaUnavailable, SizeBasis, WatchSummary, aggregate_overview, delta, own_bytes,
};
use crate::domain::{
    DisplayStatus, EntryErrorKind, TopFile, Watch, WatchId, WatchStatus, dir_flags,
};
use crate::storage::ReadStore;

impl AppService {
    /// Build the overview view model.
    pub fn overview(&self, sort: SortKey) -> super::views::OverviewModel {
        let watches = self.watches();
        // One read transaction pins every cell of this view to the same snapshot.
        let tx = match self.inner_store().read_tx() {
            Ok(tx) => tx,
            Err(_) => {
                return super::views::OverviewModel {
                    watches: Vec::new(),
                    aggregate: aggregate_overview(&[]),
                };
            }
        };
        let reader: &dyn ReadStore = &*tx;
        let snapshots: Vec<_> = watches
            .iter()
            .map(|watch| reader.snapshots(&watch.id).ok().flatten())
            .collect();
        let mut views: Vec<WatchView> = Vec::new();
        for (index, watch) in watches.iter().enumerate() {
            let status = self.derive_status_in(reader, watch).unwrap_or(WatchStatus {
                display: DisplayStatus::NeverScanned,
                last_attempt: None,
                data_from: None,
            });
            let (current, previous) = snapshots[index].clone().unzip();
            let previous = previous.flatten();
            let totals = current.as_ref().map(|s| s.totals);
            let scanned_at = current.as_ref().map(|s| s.finished_at);
            let errors_total = current.as_ref().map(|s| s.errors_total).unwrap_or(0);
            let estimated = if current
                .as_ref()
                .is_some_and(|s| s.partial_refresh_count > 0)
            {
                Estimate::of(EstimateReason::PartialRefresh)
            } else {
                Estimate::default()
            };
            let progress = self
                .active_scans()
                .into_iter()
                .find(|(id, _)| id == &watch.id)
                .and_then(|(_, p)| p);
            views.push(WatchView {
                watch: watch.clone(),
                status,
                totals,
                scanned_at,
                delta: current
                    .as_ref()
                    .map(|c| delta(c, previous.as_ref()))
                    .unwrap_or(Err(DeltaUnavailable::NoPrevious)),
                estimated,
                covered_by: Vec::new(),
                errors_total,
                progress,
            });
        }
        let summaries: Vec<WatchSummary<'_>> = watches
            .iter()
            .enumerate()
            // Missing watches have no usable data; their old snapshot numbers must not contribute to the aggregate.
            .filter(|(index, _)| views[*index].status.display != DisplayStatus::Missing)
            .map(|(index, watch)| WatchSummary {
                watch,
                snapshot: snapshots[index].as_ref().map(|(c, _)| c),
            })
            .collect();
        let aggregate = aggregate_overview(&summaries);
        for view in &mut views {
            view.covered_by = aggregate
                .overlap_groups
                .iter()
                .filter(|group| group.inners.contains(&view.watch.id))
                .map(|group| group.outer.clone())
                .collect();
            if aggregate.estimated.estimated && !view.covered_by.is_empty() {
                view.estimated = aggregate.estimated;
            }
        }
        sort_views(&mut views, sort);
        super::views::OverviewModel {
            watches: views,
            aggregate,
        }
    }

    /// Read the directory browser view.
    pub fn explorer(
        &self,
        id: &WatchId,
        path: &str,
        sort: SortKey,
    ) -> Result<DirViewModel, ServiceError> {
        let watch = self
            .watches()
            .into_iter()
            .find(|w| &w.id == id)
            .ok_or_else(|| WatchlistError::NotFoundWatch(id.to_string()))?;
        let tx = self.inner_store().read_tx()?;
        let reader: &dyn ReadStore = &*tx;
        let (current, _) = reader
            .snapshots(id)?
            .ok_or_else(|| ServiceError::Message("no snapshot for watch".to_owned()))?;
        let mut resolved = path.to_owned();
        let mut found = reader.dir(current.scan_id, &resolved)?;
        // When the path is absent from the snapshot, fall back to the nearest ancestor that still exists.
        while found.is_none() {
            resolved = match resolved.rsplit_once('/') {
                Some((parent, _)) => parent.to_owned(),
                None => String::new(),
            };
            found = reader.dir(current.scan_id, &resolved)?;
            if resolved.is_empty() && found.is_none() {
                return Err(ServiceError::Message("no root in snapshot".to_owned()));
            }
        }
        let dir = found.ok_or_else(|| ServiceError::Message("no root in snapshot".to_owned()))?;
        let basis = self.display_preferences().size_basis;
        let dir_size = basis_size(dir.totals, basis);
        let child_records = reader.children(current.scan_id, dir.dir_id)?;
        let mut children: Vec<ChildRow> = child_records
            .into_iter()
            .map(|record| {
                let percent = (dir_size > 0)
                    .then(|| basis_size(record.totals, basis) as f32 / dir_size as f32);
                ChildRow {
                    estimated: record.flags & dir_flags::TOTALS_PARTIAL != 0,
                    record,
                    percent,
                }
            })
            .collect();
        sort_children(&mut children, sort);
        let child_dirs: Vec<_> = children.iter().map(|c| c.record.clone()).collect();
        let own = own_bytes(&dir, &child_dirs, basis);
        let own_percent = (dir_size > 0).then(|| own as f32 / dir_size as f32);
        let stale = super::is_stale(
            self.inner_now(),
            current.finished_at,
            super::stale_threshold(self.inner_config()),
        );
        let top_files = reader.top_files(
            current.scan_id,
            dir.dir_id,
            self.inner_config().top_files.count,
        )?;
        Ok(DirViewModel {
            watch,
            path: resolved,
            dir,
            children,
            own_bytes: own,
            own_percent,
            snapshot: current,
            stale,
            top_files,
        })
    }

    /// Read the largest direct files of one directory in the current snapshot.
    pub fn top_files(
        &self,
        id: &WatchId,
        path: &str,
        limit: usize,
    ) -> Result<Vec<TopFile>, ServiceError> {
        let tx = self.inner_store().read_tx()?;
        let reader: &dyn ReadStore = &*tx;
        let (current, _) = reader
            .snapshots(id)?
            .ok_or_else(|| ServiceError::Message("no snapshot for watch".to_owned()))?;
        let dir = reader
            .dir(current.scan_id, path)?
            .ok_or_else(|| ServiceError::Message("path not in snapshot".to_owned()))?;
        Ok(reader.top_files(current.scan_id, dir.dir_id, limit)?)
    }

    /// Read a page of error details.
    pub fn errors(&self, id: &WatchId, offset: u32, limit: u32) -> Result<ErrorPage, ServiceError> {
        let tx = self.inner_store().read_tx()?;
        let reader: &dyn ReadStore = &*tx;
        let (current, _) = reader
            .snapshots(id)?
            .ok_or_else(|| ServiceError::Message("no snapshot for watch".to_owned()))?;
        let entries = reader.errors(current.scan_id, offset, limit)?;
        let by_kind: Vec<(EntryErrorKind, u32)> = reader.error_counts(current.scan_id)?;
        Ok(ErrorPage {
            entries,
            total: current.errors_total,
            by_kind,
        })
    }

    /// Build a report.
    pub fn report(&self, id: Option<&WatchId>, depth: u32) -> Result<Report, ServiceError> {
        let watches: Vec<Watch> = match id {
            Some(id) => vec![
                self.watches()
                    .into_iter()
                    .find(|w| &w.id == id)
                    .ok_or_else(|| WatchlistError::NotFoundWatch(id.to_string()))?,
            ],
            None => self.watches(),
        };
        let tx = self.inner_store().read_tx()?;
        let reader: &dyn ReadStore = &*tx;
        let mut reports = Vec::new();
        for watch in watches {
            let snapshot = reader.snapshots(&watch.id)?.map(|(current, _)| current);
            let dirs = match &snapshot {
                Some(snapshot) => reader.directories_up_to_depth(snapshot.scan_id, depth)?,
                None => Vec::new(),
            };
            reports.push(WatchReport {
                watch,
                snapshot,
                dirs,
            });
        }
        Ok(Report {
            generated_at: self.inner_now(),
            watches: reports,
        })
    }

    /// Reconcile by deleting scan data for watched directories no longer present in the watchlist.
    pub fn reconcile(&self) -> Result<u64, ServiceError> {
        let ids: Vec<WatchId> = self.watches().into_iter().map(|w| w.id).collect();
        Ok(self.inner_store().delete_scans_not_in(&ids)?)
    }

    /// Reset the cache. First cancel and wait for in-flight scans to finish to avoid interleaving with commits.
    pub fn reset_cache(&self) -> Result<(), ServiceError> {
        self.cancel_all();
        if !self.wait_for_scans_idle(Duration::from_secs(5)) {
            return Err(ServiceError::Message(
                "scan still running after reset timeout".to_owned(),
            ));
        }
        // A blocking scan is not registered with the coordinator; bump the generation so any
        // scan that started before this reset refuses to commit even if it is still running.
        self.bump_generation();
        Ok(self.inner_store().reset()?)
    }
}

fn sort_views(views: &mut [WatchView], sort: SortKey) {
    use std::cmp::Reverse;
    match sort {
        SortKey::SizeDesc => views.sort_by_key(|view| Reverse(view.size_value())),
        SortKey::SizeAsc => views.sort_by_key(|view| view.size_value()),
        SortKey::NameAsc => views.sort_by(|a, b| a.watch.path.cmp(&b.watch.path)),
        SortKey::NameDesc => views.sort_by(|a, b| b.watch.path.cmp(&a.watch.path)),
        SortKey::FilesDesc => views.sort_by_key(|view| Reverse(view.file_count())),
        SortKey::FilesAsc => views.sort_by_key(|view| view.file_count()),
    }
}

impl WatchView {
    fn size_value(&self) -> u64 {
        self.totals.map(|t| t.allocated_size).unwrap_or(0)
    }

    fn file_count(&self) -> u64 {
        u64::from(self.totals.map(|t| t.total_files).unwrap_or(0))
    }
}

/// Return a directory's total size using the display basis.
fn basis_size(totals: crate::domain::DirTotals, basis: SizeBasis) -> u64 {
    match basis {
        SizeBasis::Allocated => totals.allocated_size,
        SizeBasis::Logical => totals.logical_size,
    }
}

fn sort_children(children: &mut [ChildRow], sort: SortKey) {
    match sort {
        SortKey::NameAsc => children.sort_by(|a, b| a.record.name.cmp(&b.record.name)),
        SortKey::NameDesc => children.sort_by(|a, b| b.record.name.cmp(&a.record.name)),
        SortKey::FilesAsc => children.sort_by(|a, b| {
            a.record
                .totals
                .total_files
                .cmp(&b.record.totals.total_files)
        }),
        _ => children.sort_by(|a, b| {
            b.record
                .totals
                .allocated_size
                .cmp(&a.record.totals.allocated_size)
        }),
    }
}
