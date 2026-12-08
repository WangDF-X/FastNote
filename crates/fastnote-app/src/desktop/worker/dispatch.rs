use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender};
use fastnote_core::{NoteUndoState, Query};

use super::{
    board, data, load, next_command, report, save, settings_queue, timestamp, Command, Reply,
};
use crate::{journal::JournalRead, notes::NoteRead};

pub(super) fn work(
    mut path: Option<PathBuf>,
    commands: Receiver<Command>,
    replies: Sender<Reply>,
    wake: Arc<dyn Fn() + Send + Sync>,
    routine: bool,
    suppressed: bool,
) {
    let mut baseline_pending = suppressed;
    let (mut store, result) = load(&mut path, &mut baseline_pending);
    recover_reminders(&mut store);
    if !data::report_recovered(store.as_ref(), routine && result.is_ok(), &replies, &wake) {
        return;
    }
    if !report(&replies, &wake, Reply::Loaded(result.map(Box::new))) {
        return;
    }
    let mut note_undo = NoteUndoState::default();
    let mut pending = VecDeque::new();
    let mut jobs = data::Jobs::new(routine, suppressed);
    if routine {
        let available = path
            .as_deref()
            .and_then(|path| path.parent())
            .and_then(|path| fastnote_store::data::available_space(path).ok());
        if !report(&replies, &wake, Reply::DiskSpace(available)) {
            return;
        }
    }
    loop {
        if !jobs.active() {
            crate::notes::expire(store.as_mut(), path.as_deref(), &mut note_undo);
        }
        if !jobs.maybe_routine(
            &mut store,
            path.as_deref(),
            pending.is_empty() && commands.is_empty(),
            &replies,
            &wake,
        ) {
            break;
        }
        let command = if jobs.active() {
            if let Some(index) = pending.iter().position(|command| jobs.allows_read(command)) {
                pending.remove(index)
            } else {
                let done = jobs.receiver();
                if pending.len() >= 256 {
                    match done.recv() {
                        Ok(completed) => {
                            if !jobs.finish(completed, &mut store, &replies, &wake) {
                                break;
                            }
                            continue;
                        }
                        Err(_) => break,
                    }
                }
                crossbeam_channel::select! {
                    recv(done) -> completed => { match completed { Ok(completed) => { if !jobs.finish(completed, &mut store, &replies, &wake) { break; } continue; }, Err(_) => break } },
                    recv(commands) -> command => command.ok(),
                }
            }
        } else {
            pending
                .pop_front()
                .or_else(|| next_command(&commands, &mut store, path.as_deref(), &mut note_undo))
        };
        let Some(command) = command else {
            break;
        };
        if jobs.active() && !jobs.allows_read(&command) {
            pending.push_back(command);
            continue;
        }
        while pending.len() < 256 {
            let Ok(command) = commands.try_recv() else {
                break;
            };
            pending.push_back(command);
        }
        let (command, skipped) = settings_queue::coalesce(command, &mut pending);
        for id in skipped {
            if !report(&replies, &wake, Reply::SettingSuperseded { id }) {
                return;
            }
        }
        let reply = match command {
            Command::Stop => {
                jobs.cancel();
                break;
            }
            Command::Idle => continue,
            Command::DataDiscard { preparation } => {
                let residuals = jobs.discard_prepared(preparation);
                if residuals.is_empty() {
                    continue;
                }
                Reply::DataCleanup(residuals)
            }
            Command::DataRead { id, backups } => Reply::DataRead {
                id,
                result: data::read(store.as_ref(), path.as_deref(), backups),
            },
            Command::DataRun {
                id,
                operation,
                cancel,
                canceler,
            } => {
                let Some(path) = path.as_deref() else {
                    if !report(
                        &replies,
                        &wake,
                        Reply::DataDone {
                            id,
                            kind: operation.kind(),
                            result: Err(fastnote_store::data::DataError::new(
                                fastnote_store::data::DataErrorCode::PathInvalid,
                            )),
                            notify: true,
                            residuals: Vec::new(),
                        },
                    ) {
                        break;
                    }
                    continue;
                };
                if !jobs.start(
                    data::Request {
                        id,
                        operation,
                        cancel,
                        canceler,
                    },
                    &mut store,
                    path,
                    &replies,
                    &wake,
                ) {
                    break;
                }
                continue;
            }
            Command::Board {
                id,
                command,
                archived,
                selected,
            } => {
                let result =
                    board::execute(store.as_mut(), path.as_deref(), command, archived, selected);
                Reply::Board { id, result }
            }
            Command::Reload => {
                if jobs.replaced() {
                    continue;
                }
                store.take();
                note_undo.clear();
                let (new_store, result) = load(&mut path, &mut baseline_pending);
                store = new_store;
                recover_reminders(&mut store);
                if !data::report_recovered(
                    store.as_ref(),
                    routine && result.is_ok(),
                    &replies,
                    &wake,
                ) {
                    break;
                }
                Reply::Loaded(result.map(Box::new))
            }
            Command::SettingsSave { id, changes, .. } => {
                let started = Instant::now();
                let result = save(&mut store, path.as_deref(), &changes, false);
                slow(started, id, "settings");
                Reply::SettingsSaved { id, result }
            }
            Command::Save {
                id,
                changes,
                checkpoint,
            } => {
                let started = Instant::now();
                let result = save(&mut store, path.as_deref(), &changes, checkpoint);
                slow(started, id, "settings");
                Reply::Saved { id, result }
            }
            Command::Execute {
                id,
                command,
                source,
            } => {
                let started = Instant::now();
                let result = crate::tasks::execute(store.as_mut(), path.as_deref(), command);
                if started.elapsed().as_millis() > 50 {
                    tracing::warn!(
                        request_id = id,
                        source,
                        elapsed_ms = started.elapsed().as_millis() as u64,
                        "task command slow"
                    );
                }
                Reply::Executed { id, result }
            }
            Command::Query { id, query } => {
                let scope = match &query {
                    Query::Today { .. } => "today",
                    Query::Calendar { .. } => "calendar",
                    Query::TaskDetail(_) => "task_detail",
                    Query::ReminderFor { .. } => "reminder_for",
                    Query::ReminderFeed => "reminder_feed",
                    Query::NotificationStatus => "notification_status",
                };
                let started = Instant::now();
                let result = crate::tasks::query(store.as_mut(), path.as_deref(), query);
                read_time(started, id, scope);
                Reply::Queried { id, result }
            }
            Command::NoteExecute { id, command } => {
                let started = Instant::now();
                let result =
                    crate::notes::execute(store.as_mut(), path.as_deref(), command, &mut note_undo);
                slow(started, id, "note");
                Reply::NoteExecuted { id, result }
            }
            Command::NoteQuery { id, query } => {
                let scope = match &query {
                    NoteRead::List(_) => "note_list",
                    NoteRead::Detail(_) => "note_detail",
                    NoteRead::Tree => "note_tree",
                };
                let started = Instant::now();
                let result = crate::notes::query(store.as_mut(), path.as_deref(), query);
                read_time(started, id, scope);
                Reply::NoteQueried { id, result }
            }
            Command::JournalExecute { id, command } => {
                let started = Instant::now();
                let result = crate::journal::execute(store.as_mut(), path.as_deref(), command);
                slow(started, id, "journal");
                Reply::JournalExecuted { id, result }
            }
            Command::JournalQuery { id, read } => {
                let scope = match &read {
                    JournalRead::Entry(_) => "journal_entry",
                    JournalRead::Summaries { .. } => "journal_summaries",
                    JournalRead::Attachments(_) => "journal_attachments",
                    JournalRead::AttachmentView(_) => "journal_attachment_view",
                };
                let started = Instant::now();
                let result = crate::journal::query(store.as_mut(), path.as_deref(), read);
                read_time(started, id, scope);
                Reply::JournalQueried { id, result }
            }
            Command::JournalAddImage {
                id,
                entry_date,
                source,
            } => {
                let started = Instant::now();
                let result =
                    crate::journal::add_image(store.as_mut(), path.as_deref(), entry_date, &source);
                slow(started, id, "journal_image");
                Reply::JournalExecuted { id, result }
            }
            Command::ReminderDispatch { id, now } => {
                let started = Instant::now();
                let result = crate::reminders::dispatch(store.as_mut(), now);
                slow(started, id, "reminder_dispatch");
                Reply::ReminderDispatched { _id: id, result }
            }
            Command::ReminderValidate { id, intents } => Reply::ReminderValidated {
                _id: id,
                result: crate::reminders::recheck(store.as_mut(), intents),
            },
            Command::ReminderSettle {
                id,
                delivery_id,
                outcome,
                now,
            } => Reply::ReminderSettled {
                _id: id,
                result: crate::reminders::settle(store.as_mut(), &delivery_id, outcome, now),
            },
            Command::ReminderNextDue { id } => Reply::ReminderNextDue {
                _id: id,
                result: crate::reminders::next_due(store.as_mut()),
            },
            Command::ReminderResync { id, now } => Reply::ReminderResynced {
                _id: id,
                result: crate::reminders::reschedule(store.as_mut(), now),
            },
        };
        if !report(&replies, &wake, reply) {
            break;
        }
    }
}

fn recover_reminders(store: &mut Option<fastnote_store::SqliteSettings>) {
    let now = timestamp();
    match crate::reminders::recover(store.as_mut(), now) {
        Ok(count) if count > 0 => {
            tracing::warn!(recovered = count, "stale reminder claims marked failed");
        }
        Ok(_) => {}
        Err(error) => crate::reminders::diagnose(None, "reminder_recover", &error),
    }
    match crate::reminders::reschedule(store.as_mut(), now) {
        Ok(count) if count > 0 => {
            tracing::info!(
                rescheduled = count,
                "reminder cursors rebuilt after clock change"
            );
        }
        Ok(_) => {}
        Err(error) => crate::reminders::diagnose(None, "reminder_reschedule", &error),
    }
}

fn slow(started: Instant, id: u64, scope: &'static str) {
    if started.elapsed().as_millis() > 50 {
        tracing::warn!(
            request_id = id,
            command_scope = scope,
            elapsed_ms = started.elapsed().as_millis() as u64,
            "database command slow"
        );
    }
}

fn read_time(started: Instant, id: u64, scope: &'static str) {
    tracing::info!(
        phase = "db_query_completed",
        request_id = id,
        query_scope = scope,
        elapsed_us = started.elapsed().as_micros() as u64
    );
}
