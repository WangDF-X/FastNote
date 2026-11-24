use super::*;

impl Jobs {
    pub(in crate::desktop::worker) fn start(
        &mut self,
        request: Request,
        store: &mut Option<SqliteSettings>,
        path: &Path,
        replies: &Sender<Reply>,
        wake: &Arc<dyn Fn() + Send + Sync>,
    ) -> bool {
        let Request {
            id,
            operation,
            cancel,
            canceler,
        } = request;
        let kind = operation.kind();
        if self.active() || self.replaced {
            return report(
                replies,
                wake,
                Reply::DataDone {
                    id,
                    kind,
                    result: Err(DataError::new(DataErrorCode::Busy)),
                    notify: true,
                    residuals: Vec::new(),
                },
            );
        }
        if let Some(preparation) = operation.preparation() {
            if !self.prepared.as_ref().is_some_and(|(prepared, value)| {
                *prepared == preparation && value.matches(&operation)
            }) {
                return report(
                    replies,
                    wake,
                    Reply::DataDone {
                        id,
                        kind,
                        result: Err(preparation::invalid(&operation)),
                        notify: true,
                        residuals: Vec::new(),
                    },
                );
            }
        }
        if operation.prepares() {
            if let Some((_, prepared)) = self.prepared.take() {
                let residuals = discard(prepared);
                if !residuals.is_empty() && !report(replies, wake, Reply::DataCleanup(residuals)) {
                    return false;
                }
            }
        }
        let reader = if !kind.blocking() {
            match SqliteSettings::open_read_only(path) {
                Ok(reader) => Some(reader),
                Err(error) => {
                    return rejected(
                        id,
                        kind,
                        canceler,
                        error.into(),
                        self.failed_start_notice(kind, store.as_ref()),
                        replies,
                        wake,
                    )
                }
            }
        } else {
            None
        };
        let Some(current) = store.take() else {
            return rejected(
                id,
                kind,
                canceler,
                DataError::new(DataErrorCode::BackupFailed),
                self.failed_start_notice(kind, None),
                replies,
                wake,
            );
        };
        let prepared = operation
            .preparation()
            .and_then(|_| self.prepared.take().map(|(_, prepared)| prepared));
        *store = reader;
        let (sender, receiver) = bounded(256);
        let (owner, writer) = bounded::<(SqliteSettings, Option<Prepared>)>(256);
        let worker_path = path.to_path_buf();
        let progress_replies = replies.clone();
        let progress_wake = wake.clone();
        let thread = std::thread::Builder::new()
            .name("fastnote-data-task".to_owned())
            .spawn(move || {
                let Ok((current, prepared)) = writer.recv() else {
                    return;
                };
                let mut control = DataTaskControl::new(cancel, move |progress| {
                    report(
                        &progress_replies,
                        &progress_wake,
                        Reply::DataProgress { id, progress },
                    )
                });
                let mut store = Some(current);
                let result =
                    run::execute(&mut store, &worker_path, operation, prepared, &mut control)
                        .map_err(|error| task_error(kind, error));
                let _ = sender.send(Completed {
                    id,
                    kind,
                    store,
                    result,
                    residuals: control.take_residual_paths(),
                });
            });
        match thread {
            Ok(thread) => {
                let cancel = canceler.clone();
                self.active = Some(Active {
                    done: receiver,
                    thread,
                    cancel: canceler,
                    blocking: kind.blocking(),
                });
                let reported = report(replies, wake, Reply::DataStarted { id, kind, cancel });
                if !reported {
                    self.cancel();
                }
                let transferred = owner.send((current, prepared)).is_ok();
                reported && transferred
            }
            Err(error) => {
                store.take();
                *store = Some(current);
                if let Some(prepared) = prepared {
                    let residuals = discard(prepared);
                    if !residuals.is_empty()
                        && !report(replies, wake, Reply::DataCleanup(residuals))
                    {
                        return false;
                    }
                }
                rejected(
                    id,
                    kind,
                    canceler,
                    error.into(),
                    self.failed_start_notice(kind, store.as_ref()),
                    replies,
                    wake,
                )
            }
        }
    }
}
