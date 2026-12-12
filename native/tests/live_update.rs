#![cfg(windows)]

use glass_canvas_native::update::UpdateState;
use std::{thread::sleep, time::Duration};

/// 真实网络验收：拉取线上 latest.json、下载安装包并校验签名。
/// 默认忽略，发版后手动执行：`cargo test --test live_update -- --ignored`。
#[test]
#[ignore]
fn live_update_downloads_and_verifies_signature() {
    let mut update = UpdateState::default();
    update.check("1.0.0", true);
    for _ in 0..120 {
        update.poll();
        if !update.checking {
            break;
        }
        sleep(Duration::from_millis(250));
    }
    assert!(update.info.is_some(), "拉取更新清单失败：{}", update.status);

    update.download();
    for _ in 0..600 {
        update.poll();
        if !update.downloading {
            break;
        }
        sleep(Duration::from_millis(250));
    }
    assert!(
        !update.status.contains("下载失败"),
        "下载或签名校验失败：{}",
        update.status
    );
    assert!(
        update.status.contains("已下载") || update.status.contains("手动打开"),
        "未进入安装阶段：{}",
        update.status
    );
}
