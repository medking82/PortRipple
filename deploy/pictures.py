#!/usr/bin/env -S uv run --script
# /// script
# dependencies = ["fonttools", "uharfbuzz"]
# ///
"""Draws the pictures of the README files: docs/guide/<language>/*.svg.

Teal is the computer that holds the device. Blue is a computer that uses it.
You work on the left and the device is on the right. Where a computer does both,
the device has the colour.
Text becomes outlines, so every viewer sees the right glyphs for the language.
Needs Noto Sans CJK. Run it from any folder: deploy/pictures.py [SOCIAL_DIR]
"""
import pathlib
import sys

import uharfbuzz as hb

FONTS = "/usr/share/fonts/opentype/noto/NotoSansCJK-%s.ttc"
FACE = {"ja": 0, "ko": 1, "zh-CN": 2, "zh-TW": 3, "en": 0}
INK, PAPER, WHITE = "#0d1f4a", "#eef3fb", "#ffffff"
TEAL, TEAL_DARK, TEAL_PALE = "#12c9b0", "#067f74", "#d3f5ef"
BLUE, BLUE_DARK, BLUE_PALE = "#2c45ee", "#1a2cb0", "#dde3ff"
GOLD, RED, MUTED = "#ffbf47", "#c8324a", "#53648c"

TEXT = {
    "en": {
        "hero": ["Stop moving USB", "devices between", "computers."],
        "what": ["Every computer shares its own devices", "and uses the ones on the others."],
        "role": ["Shares", "Uses"],
        "name": ["Mac", "Linux PC"],
        "swap": ["Security key", "Drive"],
        "where": "macOS, Linux and Windows. No cloud, no account.",
        "key": ["Sign in on Linux", "Touch the key on the Mac"],
        "signin": "Sign in",
        "can": ["Open and copy", "Add new files", "Change or delete"],
        "archive": "Whole drive",
        "drop": "One folder",
        "pair": ["SSH key for the printer", "SSH key for the folder", "No SSH key, no access"],
        "share": ["Printer", "Folder", "Security key"],
    },
    "zh-CN": {
        "hero": ["不用再来回", "插拔 USB"],
        "what": ["每台电脑都能共享自己的设备，", "也能使用别台的设备。"],
        "role": ["共享", "使用"],
        "name": ["Mac", "Linux 电脑"],
        "swap": ["安全密钥", "磁盘"],
        "where": "macOS、Linux、Windows，不经云端，无需账号",
        "key": ["在 Linux 上登录", "触摸 Mac 上的密钥"],
        "signin": "登录",
        "can": ["打开和复制", "添加新文件", "修改或删除"],
        "archive": "整个磁盘",
        "drop": "指定文件夹",
        "pair": ["打印机的 SSH 密钥", "文件夹的 SSH 密钥", "没有 SSH 密钥，无法访问"],
        "share": ["打印机", "文件夹", "安全密钥"],
    },
    "zh-TW": {
        "hero": ["不用再來回", "插拔 USB"],
        "what": ["每台電腦都能共享自己的裝置，", "也能使用別台的裝置。"],
        "role": ["共享", "使用"],
        "name": ["Mac", "Linux 電腦"],
        "swap": ["安全金鑰", "磁碟"],
        "where": "macOS、Linux、Windows，不經雲端，免註冊帳號",
        "key": ["在 Linux 上登入", "觸碰 Mac 上的金鑰"],
        "signin": "登入",
        "can": ["開啟和複製", "加入新檔案", "修改或刪除"],
        "archive": "整個磁碟",
        "drop": "指定資料夾",
        "pair": ["印表機的 SSH 金鑰", "資料夾的 SSH 金鑰", "沒有 SSH 金鑰，無法存取"],
        "share": ["印表機", "資料夾", "安全金鑰"],
    },
    "ja": {
        "hero": ["USB の抜き差しは", "もう要らない。"],
        "what": ["どのパソコンも機器を共有でき、", "ほかのパソコンの機器も使えます。"],
        "role": ["共有", "利用"],
        "name": ["Mac", "Linux PC"],
        "swap": ["セキュリティキー", "ドライブ"],
        "where": "macOS、Linux、Windows 対応。クラウドもアカウントも不要。",
        "key": ["Linux でサインイン", "Mac のキーにタッチ"],
        "signin": "サインイン",
        "can": ["開く・コピー", "新規ファイルの追加", "変更・削除"],
        "archive": "ドライブ全体",
        "drop": "指定フォルダー",
        "pair": ["プリンター用の SSH 鍵", "フォルダー用の SSH 鍵", "SSH 鍵がなければ接続不可"],
        "share": ["プリンター", "フォルダー", "セキュリティキー"],
    },
    "ko": {
        "hero": ["USB를 옮겨 꽂는", "일은 이제 그만."],
        "what": ["모든 컴퓨터가 장치를 공유하고", "다른 컴퓨터의 장치도 씁니다."],
        "role": ["공유", "사용"],
        "name": ["Mac", "Linux PC"],
        "swap": ["보안 키", "드라이브"],
        "where": "macOS, Linux, Windows 지원. 클라우드도 계정도 필요 없습니다.",
        "key": ["Linux에서 로그인", "Mac의 보안 키 터치"],
        "signin": "로그인",
        "can": ["열기와 복사", "새 파일 추가", "변경 또는 삭제"],
        "archive": "드라이브 전체",
        "drop": "지정한 폴더",
        "pair": ["프린터용 SSH 키", "폴더용 SSH 키", "SSH 키가 없으면 접근 불가"],
        "share": ["프린터", "폴더", "보안 키"],
    },
}


class Picture:
    def __init__(self, language, width, height, fill, corner=24):
        self.language, self.width, self.height = language, width, height
        self.glyphs, self.fonts, self.body = {}, {}, []
        self.rect(0, 0, width, height, fill, corner)

    def add(self, markup):
        self.body.append(markup)

    def rect(self, x, y, w, h, fill, r=0, more=""):
        self.add(f'<rect x="{x:g}" y="{y:g}" width="{w:g}" height="{h:g}" rx="{r:g}" fill="{fill}" {more}/>')

    def circle(self, x, y, r, fill, more=""):
        self.add(f'<circle cx="{x:g}" cy="{y:g}" r="{r:g}" fill="{fill}" {more}/>')

    def line(self, path, color, width=5, more=""):
        self.add(
            f'<path d="{path}" fill="none" stroke="{color}" stroke-width="{width}" '
            f'stroke-linecap="round" stroke-linejoin="round" {more}/>'
        )

    def shape(self, text, weight):
        if weight not in self.fonts:
            data = hb.Blob.from_file_path(FONTS % weight)
            self.fonts[weight] = hb.Font(hb.Face(data, FACE[self.language]))
        buffer = hb.Buffer()
        buffer.add_str(text)
        buffer.guess_segment_properties()
        buffer.language = {"zh-CN": "zh-Hans", "zh-TW": "zh-Hant"}.get(self.language, self.language)
        # Set full-width commas and stops tight at the end of a line.
        hb.shape(self.fonts[weight], buffer, {"kern": True, "palt": self.language in ("ja", "ko")})
        return list(zip(buffer.glyph_infos, buffer.glyph_positions))

    def text(self, x, y, text, size, color, weight="Bold", anchor="start", fit=None):
        """Draws one line with its baseline at y and returns its width."""
        run = self.shape(text, weight)
        assert all(info.codepoint for info, _ in run), text
        width = sum(place.x_advance for _, place in run) / 1000
        if fit and width * size > fit:
            size = fit / width
        x -= {"start": 0, "middle": 0.5, "end": 1}[anchor] * width * size
        self.add(f'<g fill="{color}" transform="translate({x:.1f} {y:g}) scale({size / 1000:.5f} {-size / 1000:.5f})" aria-hidden="true">')
        at = 0
        for info, place in run:
            name = f"{weight[0]}{info.codepoint}"
            if name not in self.glyphs:
                pen = hb.DrawFuncs()
                out = []
                pen.set_move_to_func(lambda px, py, _: out.append(f"M{px:.0f} {py:.0f}"))
                pen.set_line_to_func(lambda px, py, _: out.append(f"L{px:.0f} {py:.0f}"))
                pen.set_cubic_to_func(lambda a, b, c, d, e, f, _: out.append(f"C{a:.0f} {b:.0f} {c:.0f} {d:.0f} {e:.0f} {f:.0f}"))
                pen.set_quadratic_to_func(lambda a, b, c, d, _: out.append(f"Q{a:.0f} {b:.0f} {c:.0f} {d:.0f}"))
                pen.set_close_path_func(lambda _: out.append("Z"))
                self.fonts[weight].draw_glyph(info.codepoint, pen, None)
                self.glyphs[name] = "".join(out)
            if self.glyphs[name]:
                self.add(f'<use href="#{name}" x="{at + place.x_offset}"/>')
            at += place.x_advance
        self.add("</g>")
        return width * size

    def save(self, path, title):
        defs = "".join(f'<path id="{n}" d="{d}"/>' for n, d in self.glyphs.items() if d)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(
            f'<svg xmlns="http://www.w3.org/2000/svg" width="{self.width}" height="{self.height}" '
            f'viewBox="0 0 {self.width} {self.height}" role="img"><title>{title}</title>'
            f"<defs>{defs}</defs>{''.join(self.body)}</svg>\n",
            encoding="utf-8",
        )

    # Things. Each takes its centre and a scale.

    def group(self, x, y, scale=1, turn=0):
        self.add(f'<g transform="translate({x:g} {y:g}) rotate({turn}) scale({scale:g})">')

    def end(self):
        self.add("</g>")

    def security_key(self, x, y, scale=1, turn=0):
        """The plug points left and ends at x."""
        self.group(x, y, scale, turn)
        self.rect(0, -15, 34, 30, "#c9d3e6", 3)
        self.rect(6, -8, 9, 5, INK)
        self.rect(6, 3, 9, 5, INK)
        self.rect(30, -25, 92, 50, INK, 14)
        self.circle(72, 0, 16, GOLD)
        self.circle(72, 0, 9, INK)
        self.circle(108, 0, 4, WHITE)
        self.end()

    def laptop(self, x, y, scale=1, color=TEAL, dark=TEAL_DARK, screen=TEAL_PALE):
        self.group(x, y, scale)
        self.rect(-118, -104, 236, 160, dark, 14)
        self.rect(-106, -92, 212, 136, screen, 6)
        self.add(f'<path d="M-150 56H150V66Q150 82 134 82H-134Q-150 82 -150 66Z" fill="{color}"/>')
        self.rect(-28, 56, 56, 8, dark, 4)
        self.end()

    def monitor(self, x, y, scale=1, color=BLUE, stand=BLUE_DARK):
        self.group(x, y, scale)
        self.rect(-14, 66, 28, 26, stand)
        self.rect(-50, 88, 100, 10, stand, 5)
        self.rect(-118, -84, 236, 154, color, 14)
        self.rect(-106, -72, 212, 130, WHITE, 6)
        self.end()

    def folder(self, x, y, scale=1, back=BLUE_DARK, front=BLUE):
        self.group(x, y, scale)
        self.add(f'<path d="M-44 -34Q-44 -42 -36 -42H-12L0 -28H36Q44 -28 44 -20V20H-44Z" fill="{back}"/>')
        self.rect(-36, -22, 72, 30, WHITE, 3)
        self.rect(-44, -12, 88, 50, front, 8)
        self.end()

    def printer(self, x, y, scale=1, dark=BLUE_DARK, body=BLUE):
        self.group(x, y, scale)
        self.rect(-26, -44, 52, 34, WHITE, 3, f'stroke="{dark}" stroke-width="5"')
        self.rect(-44, -20, 88, 44, body, 9)
        self.circle(30, -8, 4, WHITE)
        self.rect(-26, 6, 52, 36, WHITE, 3, f'stroke="{dark}" stroke-width="5"')
        self.line("M-13 19H13M-13 29H5", dark, 4)
        self.end()

    def drive(self, x, y, scale=1):
        self.group(x, y, scale)
        self.rect(-38, -48, 76, 96, TEAL_DARK, 12)
        self.circle(0, -10, 25, TEAL)
        self.circle(0, -10, 8, TEAL_DARK)
        self.circle(22, 34, 4, TEAL)
        self.end()

    def ssh_key(self, x, y, scale=1, color=GOLD, edge=INK):
        self.group(x, y, scale)
        self.line("M0 0H46M32 0V14M44 0V11", edge, 17)
        self.circle(-14, 0, 22, edge)
        self.line("M0 0H46M32 0V14M44 0V11", color, 8)
        self.circle(-14, 0, 17.5, color)
        self.circle(-14, 0, 7, edge)
        self.end()

    def tick(self, x, y, color=TEAL_DARK):
        self.circle(x, y, 27, color)
        self.line(f"M{x - 12} {y + 1}L{x - 3} {y + 10}L{x + 13} {y - 9}", WHITE, 7)

    def cross(self, x, y, color=RED):
        self.circle(x, y, 24.5, "none", f'stroke="{color}" stroke-width="5"')
        self.line(f"M{x - 8} {y - 8}L{x + 8} {y + 8}M{x + 8} {y - 8}L{x - 8} {y + 8}", color, 6)


def hero(language, width=1200, height=560, corner=24):
    """Three computers. Each holds one device and shows the other two."""
    t = TEXT[language]
    p = Picture(language, width, height, BLUE, corner)
    p.add(f'<clipPath id="edge"><rect width="{width}" height="{height}" rx="{corner}"/></clipPath><g clip-path="url(#edge)">')
    middle, right = height / 2, width - 305
    # Ripples start at the three devices and cross each other.
    ports = ((right - 72, middle - 118, GOLD), (right + 222, middle + 2, TEAL), (right - 72, middle + 186, "#aebaff"))
    for x, y, color in ports:
        for step in range(6):
            p.circle(x, y, 52 + step * 46, "none", f'stroke="{color}" stroke-width="{5 - step * 0.6:.1f}" opacity="{0.85 - step * 0.14:.2f}"')
    p.end()

    def key_icon(x, y):
        p.security_key(x - 35, y, 0.58)

    def drive_icon(x, y):
        p.drive(x, y, 0.62)

    def printer_icon(x, y):
        p.printer(x, y, 0.62)

    scale = 0.78
    for x, y, icons in (
        (right - 178, middle - 158, (drive_icon, printer_icon)),
        (right + 110, middle - 20, (key_icon, printer_icon)),
        (right - 178, middle + 146, (key_icon, drive_icon)),
    ):
        p.monitor(x, y, scale, WHITE, "#b7c2ff")
        for side, icon in zip((-39, 39), icons):
            icon(x + side, y - 6)
    # The device in each port.
    p.security_key(ports[0][0] - 14, ports[0][1], 0.92)
    p.drive(ports[1][0] + 8, ports[1][1], 1.02)
    p.printer(ports[2][0] + 34, ports[2][1], 1.1, "#7284e8", "#c9d1ff")

    lines = t["hero"]
    size = 72 if len(lines) == 3 else 92
    fit = 500 + (width - 1200)
    # One size for the whole headline.
    widest = max(sum(q.x_advance for _, q in p.shape(line, "Black")) / 1000 for line in lines)
    size = min(size, fit / widest)
    top = middle - (len(lines) * size * 1.22 + 150) / 2 + size * 0.85
    for n, line in enumerate(lines):
        p.text(64, top + n * size * 1.22, line, size, WHITE, "Black")
    y = top + (len(lines) - 1) * size * 1.22 + 66
    for n, line in enumerate(t["what"]):
        p.text(66, y + n * 40, line, 29, "#b9fff3", "Bold", fit=500)
    p.text(66, y + 40 + 52, t["where"], 23, WHITE, "Medium", fit=500)
    return p


def both(language):
    """Each computer shares its own device and uses the one of the other."""
    t = TEXT[language]
    p = Picture(language, 1200, 560, PAPER)
    mac, pc, y = 230, 970, 168
    p.laptop(mac, y, 1.06, "#3c4f80", INK, WHITE)
    p.monitor(pc, y - 8, 1.12, INK, "#3c4f80")
    # What each screen shows belongs to the other side.
    p.drive(mac, y - 26, 1.0)
    p.security_key(pc - 60, y - 15, 1.0)
    p.security_key(mac + 158, y + 74, 0.8)
    p.drive(pc - 172, y + 62, 0.86)
    p.line("M520 112H790", GOLD, 9)
    p.line("M770 92L792 112L770 132", GOLD, 9)
    p.line("M745 262H522", TEAL, 9)
    p.line("M542 242L520 262L542 282", TEAL, 9)
    p.text(655, 88, t["swap"][0], 30, INK, "Bold", "middle", fit=290)
    p.text(634, 318, t["swap"][1], 30, INK, "Bold", "middle", fit=290)
    def wide(text, size):
        return sum(q.x_advance for _, q in p.shape(text, "Bold")) / 1000 * size

    # Both rows share one left edge, so the roles read as a column.
    badge = max(wide(role, 28) for role in t["role"]) + 44
    label = min(max(wide(thing, 32) for thing in t["swap"]), 250)
    for x, name, share, use in ((mac, t["name"][0], *t["swap"]), (pc, t["name"][1], *reversed(t["swap"]))):
        left = x - (badge + 18 + label) / 2
        p.text(x, 356, name, 40, INK, "Black", "middle")
        for row, role, thing, color in ((414, t["role"][0], share, TEAL_DARK), (484, t["role"][1], use, BLUE)):
            p.rect(left, row - 26, badge, 52, color, 26)
            p.text(left + badge / 2, row + 10, role, 28, WHITE, "Bold", "middle")
            p.text(left + badge + 18, row + 12, thing, 32, INK, "Bold", fit=250)
    return p


def key(language):
    t = TEXT[language]
    p = Picture(language, 1200, 440, PAPER)
    p.monitor(270, 166, 1.25)
    p.rect(168, 108, 204, 98, BLUE_PALE, 10)
    p.rect(186, 126, 168, 14, WHITE, 7)
    p.rect(186, 156, 168, 36, BLUE, 18)
    p.text(270, 182, t["signin"], 22, WHITE, "Bold", "middle", fit=150)
    p.line("M446 166H690", BLUE, 6)
    p.line("M676 152L692 166L676 180", BLUE, 6)
    p.rect(508, 138, 112, 56, PAPER)
    p.text(564, 178, "SSH", 32, BLUE_DARK, "Bold", "middle")
    p.laptop(858, 178, 1.08)
    # A touch on the gold contact.
    for r in (42, 58):
        p.circle(1097, 254, r, "none", f'stroke="{GOLD}" stroke-width="6"')
    p.security_key(1018, 254, 1.1)
    for x, n, line, color, middle in ((270, "1", t["key"][0], BLUE, 440), (888, "2", t["key"][1], TEAL_DARK, 500)):
        width = min(sum(q.x_advance for _, q in p.shape(line, "Bold")) / 1000 * 36, middle)
        left = x - (width + 62) / 2
        p.circle(left + 23, 374, 23, color)
        p.text(left + 23, 385, n, 30, WHITE, "Bold", "middle")
        p.text(left + 62, 387, line, 36, INK, "Bold", fit=middle)
    return p


def folder(language):
    t = TEXT[language]
    p = Picture(language, 1200, 470, PAPER)
    columns = (540, 785, 1035)
    for x, line in zip(columns, t["can"]):
        p.text(x, 78, line, 30, INK, "Bold", "middle", fit=236)
    for y, name, line, marks in ((190, "archive", t["archive"], "yes no no"), (366, "drop", t["drop"], "yes yes no")):
        p.rect(28, y - 76, 1144, 152, WHITE, 20)
        if name == "archive":
            p.drive(116, y, 1.05)
        else:
            p.folder(116, y, 1.15, TEAL_DARK, TEAL)
        p.text(196, y - 2, name, 40, INK, "Black")
        p.text(196, y + 40, line, 30, MUTED, "Medium", fit=240)
        for x, mark in zip(columns, marks.split()):
            (p.tick if mark == "yes" else p.cross)(x, y)
    return p


def pair(language):
    t = TEXT[language]
    p = Picture(language, 1200, 560, PAPER)
    rows = (108, 280, 452)
    p.rect(800, 28, 372, 504, TEAL, 24)
    for y, line in zip(rows, t["share"]):
        p.rect(824, y - 64, 324, 128, WHITE, 16)
        p.text(938, y + 11, line, 32, INK, "Bold", fit=196)
    p.printer(882, rows[0], 0.8, TEAL_DARK, TEAL)
    p.folder(882, rows[1], 0.8, TEAL_DARK, TEAL)
    p.security_key(848, rows[2], 0.58)
    for y, line, allowed in zip(rows, t["pair"], (True, True, False)):
        color = BLUE if allowed else "#8a97b8"
        p.monitor(118, y - 4, 0.68, color, BLUE_DARK if allowed else "#5f6d92")
        end = 780 if allowed else 700
        p.line(f"M216 {y + 14}H{end}", color, 6, "" if allowed else 'stroke-dasharray="2 17"')
        p.text(236, y - 20, line, 32, INK if allowed else RED, "Bold", fit=430)
        if allowed:
            p.line(f"M766 {y}L782 {y + 14}L766 {y + 28}", color, 6)
            p.ssh_key(700, y + 14, 1.1)
        else:
            p.circle(742, y + 14, 27, PAPER)
            p.cross(742, y + 14)
    return p


def main():
    guide = pathlib.Path(__file__).resolve().parent.parent / "docs" / "guide"
    for language, t in TEXT.items():
        hero(language).save(guide / language / "hero.svg", "PortRipple. " + " ".join(t["hero"]))
        both(language).save(guide / language / "both.svg", f"{t['name'][0]}: {t['role'][0]} {t['swap'][0]}, {t['role'][1]} {t['swap'][1]}")
        key(language).save(guide / language / "key.svg", ". ".join(t["key"]))
        folder(language).save(guide / language / "folder.svg", f"archive: {t['archive']}. drop: {t['drop']}")
        pair(language).save(guide / language / "pair.svg", ". ".join(t["pair"]))
        if len(sys.argv) > 1:
            hero(language, 1280, 640, 0).save(pathlib.Path(sys.argv[1]) / f"social-{language}.svg", "PortRipple")


main()
