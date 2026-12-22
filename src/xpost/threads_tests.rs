use super::*;

#[test]
fn len_counts_chinese_as_one_and_emoji_as_bytes() {
    assert_eq!(threads_len("中文"), 2);
    assert_eq!(threads_len("a"), 1);
    // 常見 emoji 一個佔 4 個 UTF-8 位元組
    assert_eq!(threads_len("🎉"), 4);
    assert_eq!(threads_len("團購🎉"), 6);
}

#[test]
fn short_text_is_one_post_with_numbering() {
    let out = split_threads("團購開始\n第二行");
    assert_eq!(out.len(), 1);
    assert_eq!(out[0], "團購開始\n第二行（1/1）");
    assert!(threads_len(&out[0]) <= THREADS_LIMIT);
}

#[test]
fn empty_input_is_empty() {
    assert!(split_threads("").is_empty());
    assert!(split_threads("\n\n").is_empty());
}

#[test]
fn long_text_splits_by_lines_and_numbers_are_correct() {
    // 每行 100 個字，6 行共 600 字：500-8 預留下每則最多 4 行，拆成 2 則
    let line = "啊".repeat(100);
    let rendered = (0..6).map(|_| line.clone()).collect::<Vec<_>>().join("\n");
    let out = split_threads(&rendered);
    assert_eq!(out.len(), 2);
    assert!(out[0].ends_with("（1/2）"));
    assert!(out[1].ends_with("（2/2）"));
    for c in &out {
        assert!(threads_len(c) <= THREADS_LIMIT, "超標：{} 字", threads_len(c));
    }
}

#[test]
fn single_very_long_line_is_split_at_punctuation_not_mid_word() {
    let line = format!("{}。{}。", "甲".repeat(300), "乙".repeat(300));
    let out = split_threads(&line);
    assert!(out.len() >= 2);
    for c in &out {
        assert!(threads_len(c) <= THREADS_LIMIT, "超標：{} 字", threads_len(c));
    }
    // 兩則合起來仍含原來的兩段（去掉編號後比對純文字）
    let joined = out.join("");
    assert!(joined.contains(&"甲".repeat(10)));
    assert!(joined.contains(&"乙".repeat(10)));
}

#[test]
fn every_chunk_respects_limit_even_with_emoji() {
    let rendered = "🎉".repeat(200); // 200 個 emoji × 4 = 800，必須拆
    let out = split_threads(&rendered);
    assert!(out.len() >= 2);
    for c in &out {
        assert!(threads_len(c) <= THREADS_LIMIT, "超標：{} 字", threads_len(c));
    }
}

#[test]
fn scenario_placeholder_line_is_removed_before_splitting() {
    // 回歸測試（2026-12-11）：適用情境沒填時，提示行不可出現在任何一則串文
    let rendered = "團購開始\n（適用情境：在這行填寫，不填就整行刪掉）\n第二行";
    let out = split_threads(rendered);
    assert_eq!(out.len(), 1);
    assert!(!out[0].contains("適用情境"), "提示行漏出：{}", out[0]);
    assert!(out[0].contains("團購開始") && out[0].contains("第二行"));
}

// ---- P49：每則連結數（Threads 一則最多 5 個不同連結） ----

#[test]
fn link_count_plain_text_has_none() {
    assert_eq!(link_count("團購開始，沒有網址"), 0);
    assert_eq!(link_count(""), 0);
}

#[test]
fn link_count_counts_distinct_urls_only() {
    let u = "https://shop.example.com/products/a-b07wpddkgt";
    assert_eq!(link_count(u), 1);
    assert_eq!(link_count(&format!("{u}\n再看一次 {u}")), 1, "同一個網址只算一次");
    assert_eq!(link_count("http://a.com/x https://a.com/x"), 2, "http 與 https 算不同連結");
}

#[test]
fn link_count_stops_at_fullwidth_and_trailing_punctuation() {
    // 網址後面緊接全形標點或句點，不能把標點算進網址而變成「不同連結」
    assert_eq!(link_count("看這裡https://a.com/x，或這裡https://a.com/x。"), 1);
    assert_eq!(link_count("（https://a.com/x）與 https://a.com/x."), 1);
    assert_eq!(link_count("(https://a.com/x), https://a.com/x;"), 1);
}

#[test]
fn link_count_six_distinct_urls() {
    let text: String = (1..=6).map(|i| format!("https://a.com/p{i}\n")).collect();
    assert_eq!(link_count(&text), 6);
}
