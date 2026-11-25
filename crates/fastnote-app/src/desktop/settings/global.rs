use std::rc::Rc;
use std::time::Duration;

use fastnote_core::ShortcutCommand;
use slint::Timer;

use crate::desktop::runtime::Runtime;

impl Runtime {
    /// ENTRY-03：只执行已确认活动句柄映射；新建小记不为此创建主窗。
    pub(in crate::desktop) fn global_shortcut(self: &Rc<Self>, command: ShortcutCommand) {
        if !self.ready.get() || self.finished.get() || self.closing.get() || self.ime_composing() {
            return;
        }
        if self.data.borrow().blocks() && command != ShortcutCommand::ShowApp {
            self.show_main();
            return;
        }
        if command != ShortcutCommand::NewJournal {
            self.journal_shortcut.set(Default::default());
        }
        match command {
            ShortcutCommand::ShowApp => self.show_main(),
            ShortcutCommand::NewTask => {
                if self.dialog_blocked() {
                    self.show_main();
                    return;
                }
                self.focus_task_when_today.set(true);
                // 无窗时先确认目标路由，避免为了新建任务预读上次的业务页。
                self.dispatch_action("navigate:今日任务".to_owned());
                self.show_main();
                self.defer_requested_task_focus();
            }
            ShortcutCommand::NewNote => self.show_capture(),
            ShortcutCommand::NewJournal => self.new_journal_shortcut(),
            _ => {}
        }
    }

    /// 冷重建/数据回包和原生激活都可以推进一次性焦点，不轮询或保留窗口。
    pub(in crate::desktop) fn defer_requested_task_focus(self: &Rc<Self>) {
        if !self.focus_task_when_today.get() {
            return;
        }
        let target = self.page_target();
        Timer::single_shot(Duration::ZERO, move || {
            let Some(runtime) = target.upgrade() else {
                return;
            };
            if !runtime.focus_task_when_today.get()
                || !runtime.today_page_visible()
                || runtime.dialog_blocked()
            {
                return;
            }
            let ready = runtime.with_ui(|ui| {
                let window = ui.shell.component();
                window.get_today_mounted() && window.get_today_state() == 1
            }) == Some(true);
            if ready {
                runtime.focus_task_when_today.set(false);
                runtime.tasks.borrow_mut().resume.focus_pending = false;
                let _ = runtime.with_ui(|ui| ui.shell.component().invoke_focus_task_create());
            }
        });
    }
}
