use std::collections::{HashMap, HashSet, VecDeque};

use crate::data::{DataError, DataTaskControl};

use super::super::{format::Bundle, invalid};

pub(super) fn tasks(bundle: &Bundle, control: &mut DataTaskControl) -> Result<(), DataError> {
    let index: HashMap<_, _> = bundle
        .tasks
        .iter()
        .enumerate()
        .map(|(number, task)| (task.id.as_str(), number))
        .collect();
    let plans: HashSet<_> = bundle.plans.iter().map(|plan| plan.id.as_str()).collect();
    let mut children = vec![Vec::new(); bundle.tasks.len()];
    let mut roots = Vec::new();
    let mut plan_counts = HashMap::<&str, (u32, u32)>::new();
    for (number, task) in bundle.tasks.iter().enumerate() {
        control.check()?;
        if let Some(plan) = &task.plan_id {
            if !plans.contains(plan.as_str()) {
                return Err(invalid().at("任务", &task.id));
            }
            let counts = plan_counts.entry(plan).or_default();
            let count = if task.kind == "stage" {
                &mut counts.0
            } else {
                &mut counts.1
            };
            *count = count.checked_add(1).ok_or_else(invalid)?;
            if counts.0 > 50 || counts.1 > 2000 {
                return Err(invalid().at("计划", plan));
            }
        }
        if let Some(parent) = &task.parent_id {
            let parent_number = *index
                .get(parent.as_str())
                .ok_or_else(|| invalid().at("任务", &task.id))?;
            let parent = &bundle.tasks[parent_number];
            if task.kind != "task"
                || parent.plan_id != task.plan_id
                || (parent.kind == "task"
                    && parent.status.as_deref() != Some("done")
                    && task.status.as_deref() != Some("done")
                    && task.status != parent.status)
            {
                return Err(invalid().at("任务", &task.id));
            }
            children[parent_number].push(number);
        } else {
            roots.push(number);
        }
    }
    let mut entry = vec![0u64; bundle.tasks.len()];
    let mut exit = entry.clone();
    let mut visited = vec![false; bundle.tasks.len()];
    let mut time = 0u64;
    let mut stack: Vec<_> = roots.into_iter().map(|root| (root, false)).collect();
    while let Some((number, closing)) = stack.pop() {
        control.check()?;
        if closing {
            exit[number] = time;
            continue;
        }
        if visited[number] {
            return Err(invalid());
        }
        visited[number] = true;
        entry[number] = time;
        time = time.checked_add(1).ok_or_else(invalid)?;
        stack.push((number, true));
        stack.extend(children[number].iter().map(|child| (*child, false)));
    }
    if visited.iter().any(|seen| !seen) {
        return Err(invalid());
    } // 无根的父链必然成环。
    let ancestor = |a: usize, b: usize| entry[a] <= entry[b] && entry[b] < exit[a];
    let mut dependencies = vec![Vec::new(); bundle.tasks.len()];
    let mut degree = vec![0u32; bundle.tasks.len()];
    let mut pairs = HashSet::new();
    for dependency in &bundle.dependencies {
        control.check()?;
        super::timestamp(&dependency.created_at)?;
        let task = *index.get(dependency.task_id.as_str()).ok_or_else(invalid)?;
        let prerequisite = *index
            .get(dependency.depends_on_task_id.as_str())
            .ok_or_else(invalid)?;
        let left = &bundle.tasks[task];
        let right = &bundle.tasks[prerequisite];
        if left.kind != "task"
            || right.kind != "task"
            || left.plan_id.is_none()
            || left.plan_id != right.plan_id
            || ancestor(task, prerequisite)
            || ancestor(prerequisite, task)
            || !pairs.insert((task, prerequisite))
        {
            return Err(invalid().at("任务依赖", &dependency.task_id));
        }
        degree[task] = degree[task]
            .checked_add(1)
            .filter(|degree| *degree <= 20)
            .ok_or_else(invalid)?;
        dependencies[prerequisite].push(task);
    }
    let mut queue: VecDeque<_> = degree
        .iter()
        .enumerate()
        .filter(|(_, degree)| **degree == 0)
        .map(|(number, _)| number)
        .collect();
    let mut count = 0usize;
    while let Some(number) = queue.pop_front() {
        control.check()?;
        count = count.checked_add(1).ok_or_else(invalid)?;
        for dependent in &dependencies[number] {
            degree[*dependent] = degree[*dependent].checked_sub(1).ok_or_else(invalid)?;
            if degree[*dependent] == 0 {
                queue.push_back(*dependent);
            }
        }
    }
    if count != bundle.tasks.len() {
        return Err(invalid());
    }
    Ok(())
}
