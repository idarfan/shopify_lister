"""P45：image_store/<商品代碼>/ 底下直接放的圖（不含 retext/、replaced/ 等子資料夾），
分開計數「沒有標記」與「Orientation=n」。用法：python3 -I tools/scan_exif_orientation.py <image_store 路徑>（需要 Pillow）"""
import collections, os, sys
from PIL import Image
root = sys.argv[1]
cnt = collections.Counter()
for d in sorted(os.listdir(root)):
    dp = os.path.join(root, d)
    if not os.path.isdir(dp):
        continue
    for f in sorted(os.listdir(dp)):
        p = os.path.join(dp, f)
        if os.path.isfile(p) and f.lower().endswith(('.jpg', '.jpeg', '.png', '.webp')):
            o = Image.open(p).getexif().get(0x0112)
            cnt['沒有標記' if o is None else f'Orientation={o}'] += 1
print('image_store/<商品代碼>/ 第一層：共', sum(cnt.values()), '張', dict(cnt))
