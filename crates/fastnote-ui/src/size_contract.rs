//! 只计算源码中的尺寸令牌，支持密度分支和共享别名；不创建窗口或模拟 UI。

const DENSITY: &str = include_str!("../ui/density.slint");

pub(crate) fn pixels(source: &str, name: &str, compact: bool) -> u32 {
    let prefix = format!("out property <length> {name}:");
    let expression = source
        .lines()
        .find_map(|line| line.trim().strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("size token is missing: {name}"))
        .trim()
        .strip_suffix(';')
        .expect("size token ends with a semicolon");
    evaluate(source, expression, compact)
}

fn evaluate(source: &str, expression: &str, compact: bool) -> u32 {
    let expression = expression.trim();
    if let Some((condition, branches)) = expression.split_once(" ? ") {
        assert!(matches!(condition, "compact" | "ShellDensity.compact"));
        let (yes, no) = branches
            .split_once(" : ")
            .expect("density has both branches");
        return evaluate(source, if compact { yes } else { no }, compact);
    }
    if let Some((left, right)) = expression.split_once(" + ") {
        return evaluate(source, left, compact) + evaluate(source, right, compact);
    }
    if let Some(name) = expression.strip_prefix("ShellDensity.") {
        return pixels(DENSITY, name, compact);
    }
    if let Some(value) = expression.strip_suffix("px") {
        return value.parse().expect("size is an integer in logical pixels");
    }
    pixels(source, expression, compact)
}

#[test]
fn test_density_geometry_reads_both_branches_aliases_and_shared_row_pitch() {
    let tasks = include_str!("../ui/tasks/task-style.slint");
    for (compact, body, caption, input, row) in [(false, 14, 12, 36, 52), (true, 13, 11, 32, 44)] {
        assert_eq!(pixels(tasks, "body", compact), body);
        assert_eq!(pixels(tasks, "caption", compact), caption);
        assert_eq!(pixels(tasks, "input-height", compact), input);
        assert_eq!(pixels(tasks, "row-height", compact), row);
        assert_eq!(pixels(DENSITY, "board-row-pitch", compact), row + 8);
    }
}
