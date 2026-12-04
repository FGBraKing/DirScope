//! 估算标记：视图模型里的数字据此决定是否显示 `≈`。

/// 合计为估算值的原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstimateReason {
    /// 合计里有互相重叠的监控目录。
    Overlap,
    /// 平台不提供分配块数。
    AllocatedUnavailable,
    /// 合计里含局部刷新的数据。
    PartialRefresh,
    /// 参与合计的树里存在硬链接，跨监控目录边界的链接可能被重复计入。
    CrossWatchHardLinks,
}

/// 一个数字的估算标记。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Estimate {
    /// 数字是否为估算值。
    pub estimated: bool,
    /// 估算原因，非估算值为 `None`。
    pub reason: Option<EstimateReason>,
}

impl Estimate {
    /// 构造一个带原因的估算标记。
    pub fn of(reason: EstimateReason) -> Self {
        Self {
            estimated: true,
            reason: Some(reason),
        }
    }
}
