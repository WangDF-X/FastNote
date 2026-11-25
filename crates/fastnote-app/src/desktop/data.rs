//! DATA-01/02：内核拥有全局长任务槽位，页面只投影状态，离页不丢完成结果。

mod actions;
mod confirmation;
mod decision;
mod disk;
mod paths;
mod projection;
mod replies;
mod requests;
mod state;
mod transfer;
mod types;

pub(super) use state::DataSession;
pub(super) use types::{DataOperation, DataResult, DataSnapshot, TaskKind, TransferPreview};
