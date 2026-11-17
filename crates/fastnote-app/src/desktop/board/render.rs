use std::collections::HashSet;

use fastnote_core::{TaskId, TaskKind};
use fastnote_ui::{info_danger, info_success, info_text, BoardChoice, BoardRow};
use slint::{Model, ModelRc, VecModel};

use super::super::runtime::Runtime;

impl Runtime {
    pub(in crate::desktop) fn paint_board(&self) {
        let local = chrono::Local::now().naive_local();
        let mut state = self.board.borrow_mut();
        let mut rows = Vec::new();
        let mut visible = Vec::new();
        let selected_plan = state
            .snapshot
            .plans
            .iter()
            .find(|p| Some(p.id) == state.selected);
        let conflicts = fastnote_core::derive::plan_progress::date_conflicts(
            &state.snapshot.tasks,
            selected_plan.and_then(|p| p.start_date),
            selected_plan.and_then(|p| p.end_date),
        );
        if state.selected.is_none() {
            for plan in &state.snapshot.plans {
                let progress = state
                    .snapshot
                    .counts
                    .get(&plan.id)
                    .map(|c| {
                        if c.total == 0 {
                            "暂无任务".into()
                        } else {
                            format!("{}/{} 完成 · {}%", c.done, c.total, c.done * 100 / c.total)
                        }
                    })
                    .unwrap_or_default();
                let risk = state
                    .snapshot
                    .counts
                    .get(&plan.id)
                    .filter(|c| c.overdue > 0)
                    .map(|c| format!(" · {} 个逾期任务", c.overdue))
                    .unwrap_or_default();
                rows.push(BoardRow {
                    info: {
                        let mut parts = super::summary::date_parts(plan.start_date, plan.end_date);
                        parts.push(
                            if state
                                .snapshot
                                .counts
                                .get(&plan.id)
                                .is_some_and(|c| c.total > 0)
                            {
                                info_success(progress.clone())
                            } else {
                                info_text(progress.clone())
                            },
                        );
                        if !risk.is_empty() {
                            parts.push(info_danger(risk.trim_start_matches(" · ")));
                        }
                        ModelRc::new(VecModel::from(parts))
                    },
                    id: plan.id.to_string().into(),
                    title: plan.name.clone().into(),
                    subtitle: format!(
                        "{} ~ {} · {progress}{risk}",
                        plan.start_date
                            .map(|d| d.to_string())
                            .unwrap_or_else(|| "未设开始日期".into()),
                        plan.end_date
                            .map(|d| d.to_string())
                            .unwrap_or_else(|| "未设结束日期".into())
                    )
                    .into(),
                    ..Default::default()
                });
            }
        } else {
            let mut stack: Vec<(TaskId, i32)> = state
                .snapshot
                .tasks
                .iter()
                .filter(|t| t.parent_id.is_none())
                .rev()
                .map(|t| (t.id, 0))
                .collect();
            let mut seen = HashSet::new();
            while let Some((id, depth)) = stack.pop() {
                if !seen.insert(id) {
                    continue;
                }
                let Some(task) = state.snapshot.tasks.iter().find(|t| t.id == id) else {
                    continue;
                };
                let children: Vec<_> = state
                    .snapshot
                    .tasks
                    .iter()
                    .filter(|t| t.parent_id == Some(id))
                    .collect();
                let expanded = state.snapshot.expanded.contains(&id.to_string());
                let mut parts = Vec::new();
                let mut subtitle = if task.kind == TaskKind::Stage {
                    let mut subtree = Vec::new();
                    let mut pending = vec![id];
                    let mut visited = HashSet::new();
                    while let Some(id) = pending.pop() {
                        if !visited.insert(id) {
                            continue;
                        }
                        if let Some(t) = state.snapshot.tasks.iter().find(|t| t.id == id) {
                            subtree.push(t.clone());
                            for child in state
                                .snapshot
                                .tasks
                                .iter()
                                .filter(|c| c.parent_id == Some(id))
                            {
                                pending.push(child.id);
                            }
                        }
                    }
                    let progress = fastnote_core::derive::plan_progress::calculate(&subtree);
                    parts.push(info_text(format!("{} 个直接任务", children.len())));
                    parts.push(if progress.total == 0 {
                        info_text("暂无任务")
                    } else {
                        info_success(format!("{}/{} 完成", progress.done, progress.total))
                    });
                    parts.extend(super::summary::date_parts(task.start_date, task.due_date));
                    if progress.total == 0 {
                        "暂无任务".into()
                    } else {
                        format!(
                            "{} 个直接任务 · {}/{} 完成",
                            children.len(),
                            progress.done,
                            progress.total
                        )
                    }
                } else {
                    String::new()
                };
                if task.kind == TaskKind::Stage
                    && (task.start_date.is_some() || task.due_date.is_some())
                {
                    subtitle.push_str(&format!(
                        " · {} ~ {}",
                        task.start_date
                            .map(|d| d.to_string())
                            .unwrap_or_else(|| "未设置".into()),
                        task.due_date
                            .map(|d| d.to_string())
                            .unwrap_or_else(|| "未设置".into())
                    ));
                }
                if conflicts.contains(&task.id) {
                    subtitle.push_str(" · 日期超出范围");
                    parts.push(info_danger("日期超出范围"));
                }
                let mut task_data = super::projection::task_row(
                    task,
                    &state.snapshot.tasks,
                    state.archived,
                    local,
                    selected_plan.map(|p| p.name.as_str()),
                );
                if conflicts.contains(&task.id) {
                    let mut info: Vec<_> = task_data.info.iter().collect();
                    info.insert(0, info_danger("日期超出范围"));
                    task_data.info = ModelRc::new(VecModel::from(info));
                }
                rows.push(BoardRow {
                    id: id.to_string().into(),
                    title: task.title.clone().into(),
                    subtitle: subtitle.into(),
                    info: ModelRc::new(VecModel::from(parts)),
                    depth: depth.min(8),
                    stage: task.kind == TaskKind::Stage,
                    expanded,
                    children: !children.is_empty(),
                    task: task_data,
                    direct_count: children.len() as i32,
                    total_count: (super::projection::subtree_count(&state.snapshot.tasks, id)
                        - usize::from(task.kind == TaskKind::Stage))
                        as i32,
                });
                visible.push(id);
                if expanded {
                    for child in children.into_iter().rev() {
                        stack.push((child.id, depth + 1));
                    }
                }
            }
        }
        state.visible_ids = visible;
        let _ = self.with_ui(|ui| {
            let w = ui.shell.component();
            let counts = state.selected.and_then(|id| state.snapshot.counts.get(&id));
            w.set_board_plan_task_count(counts.map(|c| c.tasks).unwrap_or(0) as i32);
            w.set_board_plan_incomplete_count(counts.map(|c| c.incomplete).unwrap_or(0) as i32);
            let mut plans = vec![BoardChoice {
                id: "".into(),
                label: "独立任务（移出计划）".into(),
            }];
            plans.extend(state.snapshot.active_plans.iter().map(|p| BoardChoice {
                id: p.id.to_string().into(),
                label: p.name.clone().into(),
            }));
            let mut targets = vec![BoardChoice {
                id: "".into(),
                label: if w.get_board_form_kind() == "import" {
                    "请选择独立任务"
                } else {
                    "根位置（不设置父任务）"
                }
                .into(),
            }];
            for task in &state.snapshot.targets {
                if w.get_board_form_kind() == "move" {
                    let moving = w.get_board_form_id().parse::<TaskId>().ok();
                    let mut ancestor = Some(task.id);
                    let mut seen = HashSet::new();
                    let mut invalid = false;
                    while let Some(id) = ancestor {
                        if !seen.insert(id) {
                            invalid = true;
                            break;
                        }
                        if Some(id) == moving {
                            invalid = true;
                            break;
                        }
                        ancestor = state
                            .snapshot
                            .targets
                            .iter()
                            .find(|t| t.id == id)
                            .and_then(|t| t.parent_id);
                    }
                    if invalid {
                        continue;
                    }
                }
                targets.push(BoardChoice {
                    id: task.id.to_string().into(),
                    label: format!(
                        "{}{}",
                        if task.kind == TaskKind::Stage {
                            "阶段 · "
                        } else {
                            "任务 · "
                        },
                        task.title
                    )
                    .into(),
                });
            }
            w.set_board_plan_labels(ModelRc::new(VecModel::from(
                plans.iter().map(|c| c.label.clone()).collect::<Vec<_>>(),
            )));
            w.set_board_target_labels(ModelRc::new(VecModel::from(
                targets.iter().map(|c| c.label.clone()).collect::<Vec<_>>(),
            )));
            w.set_board_plans(ModelRc::new(VecModel::from(plans)));
            w.set_board_targets(ModelRc::new(VecModel::from(targets)));
            w.set_board_rows(ModelRc::new(VecModel::from(rows)));
            w.set_board_archived(state.archived);
            w.set_board_plan_id(
                state
                    .selected
                    .map(|id| id.to_string())
                    .unwrap_or_default()
                    .into(),
            );
            if let Some(plan) = state
                .snapshot
                .plans
                .iter()
                .find(|p| Some(p.id) == state.selected)
            {
                w.set_board_heading(plan.name.clone().into());
                w.set_board_description(plan.description.clone().into());
                let progress =
                    fastnote_core::derive::plan_progress::calculate(&state.snapshot.tasks);
                let text = if progress.total == 0 {
                    "暂无任务".into()
                } else {
                    format!(
                        "进度 {}/{} · {}%",
                        progress.done,
                        progress.total,
                        progress.done * 100 / progress.total
                    )
                };
                let dates = format!(
                    "{} ~ {}",
                    plan.start_date
                        .map(|d| d.to_string())
                        .unwrap_or_else(|| "未设开始日期".into()),
                    plan.end_date
                        .map(|d| d.to_string())
                        .unwrap_or_else(|| "未设结束日期".into())
                );
                let overdue = state
                    .snapshot
                    .counts
                    .get(&plan.id)
                    .map(|c| c.overdue)
                    .unwrap_or(0);
                w.set_board_summary(
                    format!(
                        "{dates} · {text}{}",
                        if overdue > 0 {
                            format!(" · {overdue} 个逾期任务")
                        } else {
                            String::new()
                        }
                    )
                    .into(),
                );
                let mut parts = super::summary::date_parts(plan.start_date, plan.end_date);
                parts.push(if progress.total == 0 {
                    info_text(text)
                } else {
                    info_success(text)
                });
                if overdue > 0 {
                    parts.push(info_danger(format!("{overdue} 个逾期任务")));
                }
                w.set_board_summary_parts(ModelRc::new(VecModel::from(parts)));
            }
        });
    }
}
