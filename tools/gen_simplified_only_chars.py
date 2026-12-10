#!/usr/bin/env python3
"""產生「簡體專用字」清單（shopify-lister-translation-spec.md P2）。

只讀資料檔，不使用 OpenCC 程式：
  STCharacters.txt：OpenCC 簡 → 繁（一對多）
  TSCharacters.txt：OpenCC 繁 → 簡（判斷某字本身是不是繁體字）
  TWVariants.txt  ：OpenCC 臺灣異體（值＝臺灣標準寫法）
  教育部「常用國字標準字體表」4808 字（甲表）官方 ODS

收錄規則：簡體字 s 同時符合
  1. s 的繁體對應裡不含 s 自己（簡≠繁，例：视→視；后→後 后 則排除）
  2. s 不是 TSCharacters.txt 的鍵（s 本身不是繁體字）
  3. s 不是 TWVariants.txt 的值（臺灣標準寫法，例：群、峰、床）    ← P2 r2（審查問題 1，使用者裁示 a）
  4. s 不在教育部甲表 4808 字內（臺灣常用字，例：晒、霉、肴）      ← P2 r2（審查問題 1，使用者裁示 b）
另外 USER_FORCED 的字一律收錄、USER_ALLOWED 的字一律不收（使用者裁示，不依資料檔）。

用法：
  python3 -I tools/gen_simplified_only_chars.py ST TS TWVariants MOE_ODS COMMIT > src/translate/simplified_only_chars.txt
  python3 -I tools/gen_simplified_only_chars.py ST TS TWVariants MOE_ODS COMMIT --report   # 列出規則 3、4 排除的字
"""
import hashlib
import html
import re
import sys
import zipfile

# 使用者指定一律視為錯誤的字：{字: 理由}
USER_FORCED = {"万": "2026-12-06 使用者裁示：「万」要寫成「萬」（OpenCC 認定 万 也是繁體異體，資料檔規則收不到）"}
# 使用者指定放行的字：{字: 理由}（教育部標準字為 祕／淒／棲，不在甲表，但臺灣常用）
USER_ALLOWED = {
    c: "2026-12-06 使用者裁示 B：臺灣常用寫法，放行（審查 P2 r1 問題 1）" for c in "秘凄栖"
}


def read_dict(path):
    """OpenCC 字典 → {鍵: [對應字...]}；略過註解與空行"""
    table = {}
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.rstrip("\n")
            if not line or line.startswith("#"):
                continue
            key, _, values = line.partition("\t")
            table[key] = values.split()
    return table


def read_moe_ods(path):
    """教育部甲表 ODS → (字集合, Unicode 欄與字不符的列)；以「常用字」欄為準"""
    xml = zipfile.ZipFile(path).read("content.xml").decode("utf-8")
    chars, mismatched = [], []
    for row in re.findall(r"<table:table-row[^>]*>(.*?)</table:table-row>", xml, re.S):
        cells = [html.unescape(re.sub(r"<[^>]+>", "", c))
                 for c in re.findall(r"<table:table-cell[^>]*>(.*?)</table:table-cell>", row, re.S)]
        if len(cells) >= 4 and re.fullmatch(r"A\d{5}", cells[1]):
            if chr(int(cells[2], 16)) != cells[3]:
                mismatched.append(cells[:4])
            chars.append(cells[3])
    if len(chars) != 4808 or len(set(chars)) != 4808:
        sys.exit(f"教育部甲表應為 4808 個不重複字，實際 {len(chars)}／{len(set(chars))}")
    return set(chars), mismatched


def sha256(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def main():
    st_path, ts_path, tw_path, moe_path, commit = sys.argv[1:6]
    report = "--report" in sys.argv[6:]
    st, ts = read_dict(st_path), read_dict(ts_path)
    tw_standard = {c for values in read_dict(tw_path).values() for c in values}
    moe, mismatched = read_moe_ods(moe_path)

    candidates = {s for s, trads in st.items() if len(s) == 1 and s not in trads and s not in ts}
    by_tw = sorted(c for c in candidates if c in tw_standard)
    by_moe = sorted(c for c in candidates if c in moe and c not in tw_standard)
    chars = sorted(((candidates - tw_standard - moe) - set(USER_ALLOWED)) | set(USER_FORCED))

    if report:
        print(f"候選（規則 1、2）：{len(candidates)} 字")
        print(f"規則 3 排除（TWVariants 臺灣標準寫法）{len(by_tw)} 字：{''.join(by_tw)}")
        print(f"規則 4 排除（教育部甲表）{len(by_moe)} 字：{''.join(by_moe)}")
        print(f"USER_ALLOWED 排除：{''.join(c for c in sorted(USER_ALLOWED) if c in candidates)}（{next(iter(USER_ALLOWED.values()))}）")
        print(f"USER_FORCED 加入：{USER_FORCED}")
        print(f"教育部 ODS Unicode 欄與字不符的列（以字為準）：{mismatched}")
        print(f"最終字表：{len(chars)} 字")
        return

    print("# 簡體專用字（由 tools/gen_simplified_only_chars.py 產生，請勿手改）")
    print(f"# 來源：OpenCC https://github.com/BYVoid/OpenCC commit {commit}，Apache License 2.0")
    print(f"# STCharacters.txt sha256 {sha256(st_path)}")
    print(f"# TSCharacters.txt sha256 {sha256(ts_path)}")
    print(f"# TWVariants.txt sha256 {sha256(tw_path)}")
    print(f"# 教育部常用國字標準字體表 ODS（https://language.moe.gov.tw/uploads/files/17694982751710.ods）sha256 {sha256(moe_path)}")
    print("# 規則：簡≠繁、本身不是繁體字（TS 鍵）、不是臺灣標準寫法（TWVariants 值）、不在教育部甲表 4808 字；另加使用者指定字")
    for c, reason in USER_FORCED.items():
        print(f"# 使用者指定收錄：{c}（{reason}）")
    for c, reason in USER_ALLOWED.items():
        print(f"# 使用者指定放行：{c}（{reason}）")
    print(f"# 共 {len(chars)} 字，每行一字")
    for c in chars:
        print(c)


if __name__ == "__main__":
    main()
