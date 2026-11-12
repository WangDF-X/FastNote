use std::collections::HashSet;

use fastnote_core::{TaskId, TaskKind, TaskStatus};
use fastnote_ui::{BoardChoice, BoardRow};
use slint::{ModelRc, VecModel};

use super::super::runtime::Runtime;

impl Runtime {
    pub(super) fn paint_board(&self) {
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
                    id: plan.id.to_string().into(),
                    title: plan.name.clone().into(),
                    subtitle: format!(
                        "{} → {} · {progress}{risk}",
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
                let status = match task.status {
                    Some(TaskStatus::Done) => 2,
                    Some(TaskStatus::InProgress) => 1,
                    _ => 0,
                };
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
                    format!(
                        "{}{}",
                        ["未开始", "进行中", "已完成"][status as usize],
                        task.due_date.map(|d| format!(" · {d}")).unwrap_or_default()
                    )
                };
                if task.kind == TaskKind::Stage
                    && (task.start_date.is_some() || task.due_date.is_some())
                {
                    subtitle.push_str(&format!(
                        " · {} → {}",
                        task.start_date
                            .map(|d| d.to_string())
                            .unwrap_or_else(|| "未设置".into()),
                        task.due_date
                            .map(|d| d.to_string())
                            .unwrap_or_else(|| "未设置".into())
                    ));
                }
                if conflicts.contains(&task.id) {
                    subtitle.push_str(" · 日期超出计划或阶段范围");
                }
                rows.push(BoardRow {
                    id: id.to_string().into(),
                    title: task.title.clone().into(),
                    subtitle: subtitle.into(),
                    depth: depth.min(8),
                    stage: task.kind == TaskKind::Stage,
                    expanded,
                    children: !children.is_empty(),
                    status,
                    parent: task
                        .parent_id
                        .map(|p| p.to_string())
                        .unwrap_or_default()
                        .into(),
                    priority: ["无优先级", "低优先级", "中优先级", "高优先级"]
                        [task.priority as usize]
                        .into(),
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
            let selected = state
                .snapshot
                .tasks
                .iter()
                .find(|t| Some(t.id) == state.node);
            let is_stage = selected.is_some_and(|t| t.kind == TaskKind::Stage);
            w.set_board_selected_stage(is_stage);
            w.set_board_selected_direct(
                state
                    .snapshot
                    .tasks
                    .iter()
                    .filter(|t| t.parent_id == state.node && state.node.is_some())
                    .count() as i32,
            );
            let mut descendants = HashSet::new();
            if let Some(id) = state.node {
                descendants.insert(id);
            }
            loop {
                let old = descendants.len();
                for t in &state.snapshot.tasks {
                    if t.parent_id.is_some_and(|id| descendants.contains(&id)) {
                        descendants.insert(t.id);
                    }
                }
                if old == descendants.len() {
                    break;
                }
            }
            w.set_board_selected_total(
                descendants.len().saturating_sub(usize::from(is_stage)) as i32
            );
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
                label: "根位置（不设置父任务）".into(),
            }];
            for task in &state.snapshot.targets {
                if Some(task.id) == state.node {
                    continue;
                }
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
            w.set_board_selected(
                state
                    .node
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
                    "{} → {}",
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
            }
        });
    }
}
