#!/usr/bin/env python3
"""Offline Guofeng Multi-Font Subset Builder & CI Zero-Missing-Glyph Gate (0 `?`).

Pure-functional script (zero classes):
1. Scans all production `.rs`/`.toml`/`.yaml`/`.json` strings across `crates/` and `assets/`.
2. Enforces zero bare Unicode Emojis / tofu dingbats inside `crates/game-client/src/ui/`.
3. Builds 4 crisp font subsets under `web-client/fonts/` (and syncs `web-client/dist/fonts/`):
   - `xianmeng_body.otf` (+ `xianmeng_cjk.otf`): Noto Sans CJK SC covering 100.0% repo glyphs
   - `xianmeng_display.otf`: Noto Serif CJK SC Bold for titles, plaques, sects, maps & seals
   - `xianmeng_kai.ttf`: AR PL UKai CN calligraphy for grand banners, seals & crit callouts
   - `xianmeng_num.ttf`: Noto Sans Mono Bold tabular numbers (zero horizontal HUD jitter)
4. Enforces multi-font gzip delta <= 320 KiB and writes `web-client/fonts/font_coverage_report.json`.
"""
import argparse
import gzip
import json
import os
import re
import shutil
import sys
from pathlib import Path
from fontTools.subset import Options, Subsetter, load_font, save_font
from fontTools.ttLib import TTFont

REPO_ROOT = Path(__file__).resolve().parent.parent
FONTS_DIR = REPO_ROOT / "web-client" / "fonts"
DIST_FONTS_DIR = REPO_ROOT / "web-client" / "dist" / "fonts"

SYS_BODY_TTC = "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"
SYS_BODY_IDX = 2  # Noto Sans CJK SC
SYS_SERIF_TTC = "/usr/share/fonts/opentype/noto/NotoSerifCJK-Bold.ttc"
SYS_SERIF_IDX = 2  # Noto Serif CJK SC Bold
SYS_KAI_TTC = "/usr/share/fonts/truetype/arphic/ukai.ttc"
SYS_KAI_IDX = 0  # AR PL UKai CN Book
SYS_NUM_TTF = "/usr/share/fonts/truetype/noto/NotoSansMono-Bold.ttf"

MAX_EXTRA_GZIP_BYTES = 320 * 1024

STR_LIT_RE = re.compile(r'"((?:[^"\\]|\\.)*)"')

# Production crates whose strings can appear in UI / game world / tooltips / logs
PROD_SCAN_DIRS = [
    "crates/game-client/src",
    "crates/game-data/data",
    "crates/game-data/src",
    "crates/game-core/src",
    "crates/shared-proto/src",
    "crates/xianguide/src",
    "crates/xiantier/src",
    "crates/xianforge-core/src",
    "crates/game-ai/src/npc_smart",
    "crates/game-server/src",
    "assets",
]

UI_EMOJI_GUARD_DIR = REPO_ROOT / "crates" / "game-client" / "src" / "ui"

# Extra curated Guofeng display/calligraphy vocabulary for titles, plaques, sects, maps & combat
DISPLAY_SEED = (
    "仙盟斩道仙途问道太虚长安城青丘桃林百草幽谷墨竹山庄沧澜龙宫剑冢雷泽火山昆仑万灵栖境"
    "天剑阁玄雷殿灵虚宫济世谷散修素衣拜师入门问道选星九重仙塔二十八宿五岳诛邪八卦玄域"
    "戊丁丙乙甲品阶自由交易行囊乾坤袋召唤灵兽灵宠洗炼打书合成培育炼丹锻造法器御灵驿站"
    "人物属性装备强化宝石镶嵌燃烧满宝续燃灵药定灵玉银两帮派结义仙盟领地帮战世界频道"
    "暴击破防封印闪避格挡神佑复活连击反击冰冻灼烧中毒治疗护盾胜利败北回合倒计时启战"
    "登录创角捏脸眉心花钿外观试穿青云玄铁紫霄赤焰墨竹冰雪流霜道袍霸王重甲星纹法衣"
    "云灵团九尾灵狐灵渊小神龙青莲花仙玄武灵龟玉角祥麟寒霜仙鹤赤羽丹凰墨玉机关星官"
    "角木蛟亢金龙氐土貉房日兔心月狐尾火虎箕水豹斗木獬牛金牛女土蝠虚日鼠危月燕室火猪壁水貐"
    "奎木狼娄金狗胃土雉昴日鸡毕月乌觜火猴参水猿井木犴鬼金羊柳土獐星日马张月鹿翼火蛇轸水蚓"
    "乾坤震巽坎离艮兑天地玄黄宇宙洪荒大道无极剑气纵横紫霄神雷青莲济世太极两仪"
    "三界九州山河凡尘九重天十八层地狱上下中六狱南天云阙青冥灵风瑶池翠微紫薇赤明丹霞玉清凌霄大罗"
    "拔舌剪刀铁树孽镜蒸笼铜柱刀山冰油锅牛坑石压舂臼血池枉死磔刑石磨刀锯阿鼻轮回渊鬼门古道登仙阶北"
    "★☆✓·—…×÷±→←↑↓↔【】「」《》·、，。！？：；（）"
)

KAI_SEED = (
    "仙盟斩道天剑阁玄雷殿灵虚宫济世谷长安城青丘桃林百草幽谷墨竹山庄沧澜龙宫昆仑太虚万灵栖境"
    "问道选星二十八宿九重仙塔五岳诛邪八卦玄域戊丁丙乙甲品仙金紫霄碧玉朱印燃烧破防暴击"
    "封印闪避格挡神佑复活胜利启战参战行囊灵兽舆图坊市道统修为结义乾坤无极剑意雷霆青莲"
    "九州山河九霄仙录幽冥地志三界重天狱"
    "登录创角进入仙途返回重置确认取消保存★·【】「」《》"
)

NUMERIC_CHARS = (
    "0123456789+-.,:/%×*()[]{}|#~=<>!? "
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
    "★万亿秒品阶层星回合血蓝怒攻防速资级代银玉"
)


def is_forbidden_ui_emoji(cp: int) -> bool:
    if 0x1F300 <= cp <= 0x1FAFF:
        return True
    if cp in (0x2694, 0x26A0, 0x2726, 0x2756, 0x274C, 0x2705, 0x26A1, 0x2699):
        return True
    return False


def scan_forbidden_ui_emojis() -> list[tuple[str, int, str, str]]:
    violations: list[tuple[str, int, str, str]] = []
    for root, _, files in os.walk(UI_EMOJI_GUARD_DIR):
        for fn in sorted(files):
            if not fn.endswith(".rs"):
                continue
            fp = Path(root) / fn
            rel = str(fp.relative_to(REPO_ROOT))
            for ln, line in enumerate(fp.read_text(encoding="utf-8", errors="ignore").splitlines(), 1):
                code = line.split("//", 1)[0]
                for m in STR_LIT_RE.finditer(code):
                    for ch in m.group(1):
                        if is_forbidden_ui_emoji(ord(ch)):
                            violations.append((rel, ln, ch, hex(ord(ch))))
    return violations


def collect_repo_chars() -> tuple[set[str], dict[str, str]]:
    chars: set[str] = set(chr(c) for c in range(0x20, 0x7F))
    chars.update(DISPLAY_SEED)
    chars.update(KAI_SEED)
    chars.update(NUMERIC_CHARS)
    first_seen: dict[str, str] = {}

    for rel_dir in PROD_SCAN_DIRS:
        base = REPO_ROOT / rel_dir
        if not base.exists():
            continue
        for root, _, files in os.walk(base):
            if "/tests" in root or "/target" in root:
                continue
            for fn in sorted(files):
                if not fn.endswith((".rs", ".toml", ".yaml", ".json")):
                    continue
                fp = Path(root) / fn
                rel = str(fp.relative_to(REPO_ROOT))
                txt = fp.read_text(encoding="utf-8", errors="ignore")
                extracted = []
                if fn.endswith(".rs"):
                    for line in txt.splitlines():
                        code = line.split("//", 1)[0]
                        for m in STR_LIT_RE.finditer(code):
                            extracted.append(m.group(1))
                else:
                    extracted.append(txt)
                for seg in extracted:
                    for ch in seg:
                        cp = ord(ch)
                        if cp >= 0x20 and not is_forbidden_ui_emoji(cp):
                            chars.add(ch)
                            if cp >= 0x80 and ch not in first_seen:
                                first_seen[ch] = rel
    return chars, first_seen


def subset_font_file(src_path: str, font_number: int, unicodes: set[int], out_path: Path) -> tuple[int, int, int]:
    opts = Options()
    opts.font_number = font_number
    opts.layout_features = ["kern", "liga", "tnum"]
    opts.hinting = False
    opts.desubroutinize = False
    opts.name_IDs = [1, 2, 4, 6]
    opts.drop_tables += ["DSIG", "GPOS", "GSUB"] if out_path.name == "xianmeng_num.ttf" else ["DSIG"]
    font = load_font(src_path, opts)
    avail = set(font.getBestCmap().keys())
    keep = unicodes & avail
    subsetter = Subsetter(options=opts)
    subsetter.populate(unicodes=keep)
    subsetter.subset(font)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    save_font(font, str(out_path), opts)
    raw = out_path.read_bytes()
    gz_len = len(gzip.compress(raw, compresslevel=9))
    return len(keep), len(raw), gz_len


def build_all() -> dict:
    violations = scan_forbidden_ui_emojis()
    if violations:
        print("RED CARD: Forbidden bare emojis/dingbats found in UI:", file=sys.stderr)
        for rel, ln, ch, hx in violations:
            print(f"  {rel}:{ln}: {ch!r} ({hx})", file=sys.stderr)
        sys.exit(2)

    repo_chars, first_seen = collect_repo_chars()
    # Keep existing common CJK characters already in xianmeng_cjk.otf so player chat input stays rich
    old_cjk = FONTS_DIR / "xianmeng_cjk.otf"
    body_unicodes = {ord(c) for c in repo_chars}
    if old_cjk.exists():
        try:
            old_cmap = TTFont(str(old_cjk)).getBestCmap()
            body_unicodes.update(old_cmap.keys())
        except Exception:
            pass

    # Display serif covers curated titles + ASCII + digits + punctuation
    display_unicodes = {ord(c) for c in DISPLAY_SEED} | set(range(0x20, 0x7F))
    # Kai calligraphy covers concise flagship banners, sects, grades & combat callouts
    kai_unicodes = {ord(c) for c in KAI_SEED} | set(range(0x20, 0x7F))
    # Tabular numeric font covers digits, symbols & basic Latin
    num_unicodes = {ord(c) for c in NUMERIC_CHARS}

    body_path = FONTS_DIR / "xianmeng_body.otf"
    cjk_compat_path = FONTS_DIR / "xianmeng_cjk.otf"
    disp_path = FONTS_DIR / "xianmeng_display.otf"
    kai_path = FONTS_DIR / "xianmeng_kai.ttf"
    num_path = FONTS_DIR / "xianmeng_num.ttf"

    b_glyphs, b_raw, b_gz = subset_font_file(SYS_BODY_TTC, SYS_BODY_IDX, body_unicodes, body_path)
    shutil.copy2(body_path, cjk_compat_path)
    d_glyphs, d_raw, d_gz = subset_font_file(SYS_SERIF_TTC, SYS_SERIF_IDX, display_unicodes, disp_path)
    k_glyphs, k_raw, k_gz = subset_font_file(SYS_KAI_TTC, SYS_KAI_IDX, kai_unicodes, kai_path)
    n_glyphs, n_raw, n_gz = subset_font_file(SYS_NUM_TTF, 0, num_unicodes, num_path)

    if DIST_FONTS_DIR.exists():
        for p in (body_path, cjk_compat_path, disp_path, kai_path, num_path):
            shutil.copy2(p, DIST_FONTS_DIR / p.name)

    extra_gz = d_gz + k_gz + n_gz
    report = verify_fonts(repo_chars, first_seen, extra_gz_override=extra_gz)
    report["built"] = {
        "xianmeng_body.otf": {"glyphs": b_glyphs, "raw_bytes": b_raw, "gzip_bytes": b_gz},
        "xianmeng_display.otf": {"glyphs": d_glyphs, "raw_bytes": d_raw, "gzip_bytes": d_gz},
        "xianmeng_kai.ttf": {"glyphs": k_glyphs, "raw_bytes": k_raw, "gzip_bytes": k_gz},
        "xianmeng_num.ttf": {"glyphs": n_glyphs, "raw_bytes": n_raw, "gzip_bytes": n_gz},
        "extra_multi_font_gzip_bytes": extra_gz,
        "extra_gzip_budget_bytes": MAX_EXTRA_GZIP_BYTES,
    }
    (FONTS_DIR / "font_coverage_report.json").write_text(
        json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    return report


def verify_fonts(repo_chars=None, first_seen=None, extra_gz_override=None) -> dict:
    violations = scan_forbidden_ui_emojis()
    if violations:
        print("CI FAIL: Forbidden bare emojis found in UI:", file=sys.stderr)
        for rel, ln, ch, hx in violations:
            print(f"  {rel}:{ln}: {ch!r} ({hx})", file=sys.stderr)
        sys.exit(2)

    if repo_chars is None or first_seen is None:
        repo_chars, first_seen = collect_repo_chars()

    cjk_path = FONTS_DIR / "xianmeng_cjk.otf"
    if not cjk_path.exists():
        print(f"CI FAIL: missing {cjk_path}", file=sys.stderr)
        sys.exit(2)

    cmap = set(TTFont(str(cjk_path)).getBestCmap().keys())
    missing = []
    for ch in sorted(repo_chars, key=ord):
        if ord(ch) not in cmap:
            missing.append({"char": ch, "codepoint": hex(ord(ch)), "first_seen": first_seen.get(ch, "<seed>")})

    extra_gz = extra_gz_override
    if extra_gz is None:
        extra_gz = 0
        for name in ("xianmeng_display.otf", "xianmeng_kai.ttf", "xianmeng_num.ttf"):
            p = FONTS_DIR / name
            if not p.exists():
                print(f"CI FAIL: missing {p}", file=sys.stderr)
                sys.exit(2)
            extra_gz += len(gzip.compress(p.read_bytes(), compresslevel=9))

    report = {
        "repo_unique_chars": len(repo_chars),
        "body_font_glyphs": len(cmap),
        "missing_count": len(missing),
        "coverage_pct": round(100.0 * (len(repo_chars) - len(missing)) / max(len(repo_chars), 1), 3),
        "missing_chars": missing,
        "ui_emoji_violations": len(violations),
        "extra_multi_font_gzip_bytes": extra_gz,
        "extra_gzip_budget_bytes": MAX_EXTRA_GZIP_BYTES,
    }
    if missing:
        print(f"CI FAIL: {len(missing)} missing glyphs in xianmeng_cjk.otf:", file=sys.stderr)
        for m in missing[:30]:
            print(" ", m, file=sys.stderr)
        sys.exit(2)
    if extra_gz > MAX_EXTRA_GZIP_BYTES:
        print(
            f"CI FAIL: multi-font gzip delta {extra_gz} B exceeds budget {MAX_EXTRA_GZIP_BYTES} B",
            file=sys.stderr,
        )
        sys.exit(2)
    return report


def main() -> None:
    ap = argparse.ArgumentParser(description="Build & CI-verify XianArtis Guofeng font subsets.")
    ap.add_argument("--check", action="store_true", help="CI check only (zero missing glyphs, zero emojis, gzip budget)")
    args = ap.parse_args()
    report = verify_fonts() if args.check else build_all()
    print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
