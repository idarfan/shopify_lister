//! 上架欄位 P3.5：把後台手動改過的商品以線上為準同步回本機紀錄（只讀 Shopify，不寫入）。
//!
//! 用法：`sync_listed --db <products.db> <商品ID=ASIN>... [--apply]`
//! - 不加 `--apply`：只列出變更（舊值 → 新值），不寫入。
//! - 加 `--apply`：先把 DB 複製成 `<db>.bak-p35-<時間>`，整批寫入，再重算一次確認剩 0 筆差異。

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use shopify_lister::listing_sync::{parse_target, plan, Plan, Target};

struct Args {
    db: PathBuf,
    targets: Vec<Target>,
    apply: bool,
}

fn parse_args() -> Result<Args> {
    let mut db = None;
    let mut targets = vec![];
    let mut apply = false;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--db" => db = Some(PathBuf::from(it.next().ok_or_else(|| anyhow!("--db 後面要接資料庫路徑"))?)),
            "--apply" => apply = true,
            other => targets.push(parse_target(other).map_err(|e| anyhow!(e))?),
        }
    }
    let db = db.ok_or_else(|| anyhow!("要指定 --db <products.db>"))?;
    if targets.is_empty() {
        bail!("要給至少一件 商品ID=ASIN");
    }
    Ok(Args { db, targets, apply })
}

fn print_plan(p: &Plan) {
    for c in &p.changes {
        println!("  [{}] {}：{} → {}", c.listed_id, c.label, c.old, c.new);
    }
    for s in &p.skipped {
        println!("  略過：{}", s);
    }
    for r in &p.refused {
        println!("  ⛔ 拒絕：{}", r);
    }
    println!("變更 {} 筆、略過 {} 件、拒絕 {} 件", p.changes.len(), p.skipped.len(), p.refused.len());
}

fn backup(db: &Path) -> Result<PathBuf> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let dest = db.with_file_name(format!("{}.bak-p35-{}", db.file_name().and_then(|s| s.to_str()).unwrap_or("products.db"), stamp));
    std::fs::copy(db, &dest).with_context(|| format!("備份 {} 失敗", db.display()))?;
    Ok(dest)
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = parse_args()?;
    if !args.db.is_file() {
        bail!("找不到資料庫：{}", args.db.display());
    }
    let gids: Vec<String> = args.targets.iter().map(|t| t.product_gid.clone()).collect();
    let online = shopify_lister::shopify::read_listing_online(&gids).await?;
    let mut conn = shopify_lister::db::open_db(&args.db)?;
    let rows = shopify_lister::db::listing_sync_store::load_rows(&conn)?;
    let p = plan(&args.targets, &online, &rows);
    println!("== 同步計畫（線上為準；只讀 Shopify）");
    print_plan(&p);
    if !args.apply {
        println!("（未寫入；確認後加 --apply）");
        return Ok(());
    }
    if !p.refused.is_empty() {
        bail!("有拒絕的商品，整批不寫；先處理上面的 ⛔");
    }
    if p.changes.is_empty() {
        println!("本機已和線上一致，不寫入、不備份");
        return Ok(());
    }
    let saved = backup(&args.db)?;
    println!("已備份：{}", saved.display());
    shopify_lister::db::listing_sync_store::apply(&mut conn, &p.changes)?;
    let again = plan(&args.targets, &online, &shopify_lister::db::listing_sync_store::load_rows(&conn)?);
    println!("== 寫入後重算（本機 vs 線上）");
    print_plan(&again);
    if !again.changes.is_empty() {
        bail!("寫入後仍有 {} 筆差異", again.changes.len());
    }
    Ok(())
}
