//! 内置词法表的加载测试。

use super::index;

#[test]
fn every_compiled_language_loads() {
    for i in 0..index().len() {
        assert!(
            super::available(i as u8),
            "compiled language {i} does not load"
        );
    }
}
