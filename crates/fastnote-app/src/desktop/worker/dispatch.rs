use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender};
use fastnote_core::{NoteUndoState, Query};

use super::{board, load, next_command, report, save, settings_queue, Command, Reply};
use crate::{journal::JournalRead, notes::NoteRead};

pub(super) fn work(
    mut path: Option<PathBuf>,
    commands: Receiver<Command>,
    replies: Sender<Reply>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    let (mut store, result) = load(&mut path);
    if !report(&replies, &wake, Reply::Loaded(result.map(Box::new))) {
        return;
    }
    let mut note_undo = NoteUndoState::default();
    let mut pending = VecDeque::new();
    loop {
        crate::notes::expire(store.as_mut(), path.as_deref(), &mut note_undo);
        let command = pending
            .pop_front()
            .or_else(|| next_command(&commands, &mut store, path.as_deref(), &mut note_undo));
        let Some(command) = command else {
            break;
        };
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
            Command::Stop => break,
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
                store.take();
                note_undo.clear();
                let (new_store, result) = load(&mut path);
                store = new_store;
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
        };
        if !report(&replies, &wake, reply) {
            break;
        }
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
