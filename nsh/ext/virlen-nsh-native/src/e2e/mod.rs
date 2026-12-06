//! 只在测试里编进来的「服务端替身 + 端到端用例」。
//!
//! 放 `src/` 而不是 `tests/`：host 侧要复用 `signaling.rs` 的 `SignalingClient`
//! 与 `peer.rs` 的 `WireCandidate`（都是 crate 私有），`tests/` 下的集成测试看不见它们。
//! 用私有 API 在这里是**优点**：验证的正是产品代码那条路径，而不是另写一份。

mod fake_signaling;
mod link;
