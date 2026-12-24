//! 入口层内嵌基线知识包（`packs/free.rkpack`）薄壳 crate。
//!
//! 仅由顶层二进制与 WASM 入口依赖，避免更新 `packs/free.rkpack` 时触发
//! `readux-pack -> readux-nlp -> readux-construction -> readux-storage -> readux-core` 整树级联重编。

#[cfg(feature = "embed-free-pack")]
const EMBEDDED_FREE_PACK_BYTES: &[u8] = include_bytes!("../../../packs/free.rkpack");

/// 返回编译期内嵌的 `packs/free.rkpack` 字节流（关闭 `embed-free-pack` 特性时返回 `None`）。
pub fn embedded_free_pack_bytes() -> Option<&'static [u8]> {
    #[cfg(feature = "embed-free-pack")]
    {
        Some(EMBEDDED_FREE_PACK_BYTES)
    }
    #[cfg(not(feature = "embed-free-pack"))]
    {
        None
    }
}

/// 将内嵌基线包注册至 `readux-pack` 全局引导槽位（幂等）。
pub fn ensure_registered() {
    if let Some(bytes) = embedded_free_pack_bytes() {
        readux_pack::register_embedded_free_pack(bytes);
    }
}
