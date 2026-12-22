"""P45：image_store/<商品代碼>/ 底下直接放的圖（不含 retext/、replaced/ 等子資料夾），
分開計數「沒有標記」與「Orientation=n」。用法：python3 -I tools/scan_exif_orientation.py <image_store 路徑>（需要 Pillow）
P46：讀不出來的檔案記為「讀不出來」並列出路徑，不中止掃描。"""
import collections, os, sys
from PIL import Image
root = sys.argv[1]
cnt = collections.Counter()
unreadable = []
for d in sorted(os.listdir(root)):
    dp = os.path.join(root, d)
    if not os.path.isdir(dp):
        continue
    for f in sorted(os.listdir(dp)):
        p = os.path.join(dp, f)
        if os.path.isfile(p) and f.lower().endswith(('.jpg', '.jpeg', '.png', '.webp')):
            try:
                with Image.open(p) as img:
                    o = img.getexif().get(0x0112)
            except Exception as e:  # 壞檔、格式不符：記下來繼續掃
                cnt['讀不出來'] += 1
                unreadable.append((p, type(e).__name__))
                continue
            cnt['沒有標記' if o is None else f'Orientation={o}'] += 1
print('image_store/<商品代碼>/ 第一層：共', sum(cnt.values()), '張', dict(cnt))
for p, err in unreadable:
    print('讀不出來：', p, f'（{err}）')
