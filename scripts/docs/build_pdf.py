#!/usr/bin/env python3
"""Builds docs/WorkShell_Documentation_ES.pdf from its Markdown source.

Usage: python3 scripts/docs/build_pdf.py [--md docs/…md] [--out docs/…pdf]

Supports the Markdown subset the document uses: YAML-like front matter,
'#' section titles (numbered «N. Título»), paragraphs with **bold**, *italic*
and `code`, bullet and numbered lists (nested by two spaces), tables,
fenced code blocks, block quotes and images. Section «3. Índice» receives the
table of contents with page numbers. Fonts: DejaVu (all Spanish characters).
"""
import argparse
import html
import os
import re
from datetime import datetime

from reportlab.lib import colors
from reportlab.lib.enums import TA_CENTER
from reportlab.lib.pagesizes import A4
from reportlab.lib.styles import ParagraphStyle
from reportlab.lib.units import cm
from reportlab.lib.utils import ImageReader
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.platypus import (
    BaseDocTemplate,
    CondPageBreak,
    Flowable,
    Frame,
    Image,
    KeepTogether,
    ListFlowable,
    ListItem,
    NextPageTemplate,
    PageBreak,
    PageTemplate,
    Paragraph,
    Preformatted,
    Spacer,
    Table,
    TableStyle,
)
from reportlab.platypus.tableofcontents import TableOfContents

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
FONTS = "/usr/share/fonts/truetype/dejavu"
pdfmetrics.registerFont(TTFont("DV", f"{FONTS}/DejaVuSans.ttf"))
pdfmetrics.registerFont(TTFont("DV-B", f"{FONTS}/DejaVuSans-Bold.ttf"))
pdfmetrics.registerFont(TTFont("DV-I", f"{FONTS}/DejaVuSans-Oblique.ttf"))
pdfmetrics.registerFont(TTFont("DV-BI", f"{FONTS}/DejaVuSans-BoldOblique.ttf"))
pdfmetrics.registerFont(TTFont("DVM", f"{FONTS}/DejaVuSansMono.ttf"))
pdfmetrics.registerFontFamily("DV", normal="DV", bold="DV-B", italic="DV-I", boldItalic="DV-BI")

PURPLE = colors.HexColor("#6d28d9")
DARK = colors.HexColor("#1f1235")
SOFT = colors.HexColor("#f5f3ff")
LINE = colors.HexColor("#ddd6fe")
MUTED = colors.HexColor("#5b5570")

S = {
    "body": ParagraphStyle("body", fontName="DV", fontSize=10, leading=14.5, textColor=DARK, spaceAfter=6),
    "h1": ParagraphStyle("h1", fontName="DV-B", fontSize=17, leading=22, textColor=PURPLE, spaceBefore=4, spaceAfter=10),
    "cell": ParagraphStyle("cell", fontName="DV", fontSize=8.6, leading=11.5, textColor=DARK),
    "cellh": ParagraphStyle("cellh", fontName="DV-B", fontSize=8.6, leading=11.5, textColor=colors.white),
    "code": ParagraphStyle("code", fontName="DVM", fontSize=8.2, leading=11, textColor=DARK),
    "quote": ParagraphStyle("quote", fontName="DV", fontSize=10, leading=14.5, textColor=DARK, leftIndent=10),
    "caption": ParagraphStyle("caption", fontName="DV-I", fontSize=8.6, leading=11, textColor=MUTED, alignment=TA_CENTER, spaceAfter=10),
    "toc1": ParagraphStyle("toc1", fontName="DV", fontSize=10, leading=15, textColor=DARK, leftIndent=8),
}


def inline(text: str) -> str:
    """Markdown inline markup → ReportLab paragraph markup."""
    codes = []

    def keep(m):
        codes.append(m.group(1))
        return f"\x00{len(codes) - 1}\x00"

    e = html.escape(re.sub(r"`([^`]+)`", keep, text), quote=False)
    e = re.sub(r"\*\*(.+?)\*\*", r"<b>\1</b>", e)
    e = re.sub(r"(?<![\w*])\*(?!\s)(.+?)(?<!\s)\*(?![\w*])", r"<i>\1</i>", e)
    return re.sub(
        r"\x00(\d+)\x00",
        lambda m: f'<font name="DVM" size="8.6" backColor="#f1ecfb">{html.escape(codes[int(m.group(1))])}</font>',
        e,
    )


class Cover(Flowable):
    """Full-page cover drawn on the canvas."""

    def __init__(self, meta):
        super().__init__()
        self.meta = meta

    def wrap(self, aw, ah):
        return aw, ah

    def draw(self):
        c = self.canv
        w, h = A4
        c.saveState()
        c.translate(-2.2 * cm, -2.2 * cm)  # back to page coordinates
        c.setFillColor(PURPLE)
        c.rect(0, h * 0.42, w, h * 0.58, stroke=0, fill=1)
        c.setFillColor(colors.HexColor("#7c3aed"))
        c.circle(w * 0.88, h * 0.95, 4.2 * cm, stroke=0, fill=1)
        icon = os.path.join(ROOT, "src-tauri/icons/256x256.png")
        if os.path.exists(icon):
            c.drawImage(ImageReader(icon), 2.4 * cm, h * 0.72, 3.4 * cm, 3.4 * cm, mask="auto")
        c.setFillColor(colors.white)
        c.setFont("DV-B", 34)
        c.drawString(2.4 * cm, h * 0.62, self.meta.get("title", "WorkShell"))
        c.setFont("DV", 16)
        c.drawString(2.4 * cm, h * 0.62 - 1.0 * cm, self.meta.get("subtitle", ""))
        c.setFont("DV", 12)
        c.drawString(2.4 * cm, h * 0.62 - 1.9 * cm, f"Versión {self.meta.get('version', '')}")
        c.setFillColor(DARK)
        c.setFont("DV-B", 12)
        y = h * 0.42 - 2.2 * cm
        rows = [
            ("Autor y mantenedor", self.meta.get("author", "")),
            ("Fecha", self.meta.get("date", "")),
            ("Licencia", self.meta.get("license", "")),
            ("Idioma", "Español"),
            ("Estado", "Versión de desarrollo, no publicada"),
        ]
        for k, v in rows:
            c.setFont("DV-B", 11)
            c.drawString(2.4 * cm, y, k)
            c.setFont("DV", 11)
            c.drawString(7.4 * cm, y, v)
            y -= 0.75 * cm
        c.setFont("DV", 8.5)
        c.setFillColor(MUTED)
        c.drawString(2.4 * cm, 2.0 * cm, "Generado a partir de docs/WorkShell_Documentation_ES.md con scripts/docs/build_pdf.py")
        c.restoreState()


class Doc(BaseDocTemplate):
    def __init__(self, path, meta, **kw):
        super().__init__(path, pagesize=A4, leftMargin=2.2 * cm, rightMargin=2.2 * cm, topMargin=2.4 * cm, bottomMargin=2.2 * cm,
                         title=f"{meta.get('title')} — {meta.get('subtitle')}", author=meta.get("author", ""),
                         subject=f"Documentación de {meta.get('title')} {meta.get('version', '').split()[0]}", creator="scripts/docs/build_pdf.py", **kw)
        self.meta = meta
        frame = Frame(self.leftMargin, self.bottomMargin, self.width, self.height, id="f")
        self.addPageTemplates([
            PageTemplate(id="cover", frames=[frame], onPage=lambda c, d: None),
            PageTemplate(id="body", frames=[frame], onPageEnd=self.decorate),
        ])
        self.current = ""

    def decorate(self, c, d):
        w, h = A4
        c.saveState()
        c.setStrokeColor(LINE)
        c.setLineWidth(0.6)
        c.line(2.2 * cm, h - 1.6 * cm, w - 2.2 * cm, h - 1.6 * cm)
        c.line(2.2 * cm, 1.5 * cm, w - 2.2 * cm, 1.5 * cm)
        c.setFont("DV", 8)
        c.setFillColor(MUTED)
        c.drawString(2.2 * cm, h - 1.35 * cm, f"{self.meta.get('title')} {self.meta.get('version', '')} · Documentación")
        c.drawRightString(w - 2.2 * cm, h - 1.35 * cm, self.current)
        c.drawString(2.2 * cm, 1.05 * cm, "GPL-3.0-or-later · Sergio Alfaro Lorite")
        c.drawRightString(w - 2.2 * cm, 1.05 * cm, f"Página {d.page}")
        c.restoreState()

    def afterFlowable(self, f):
        if isinstance(f, Paragraph) and f.style.name == "h1":
            text = f.getPlainText()
            self.current = text
            key = f"s{abs(hash(text))}"
            self.canv.bookmarkPage(key)
            self.canv.addOutlineEntry(text, key, level=0)
            self.notify("TOCEntry", (0, text, self.page, key))


def table(rows, width):
    header, body = rows[0], rows[1:]
    data = [[Paragraph(inline(c), S["cellh"]) for c in header]]
    data += [[Paragraph(inline(c), S["cell"]) for c in r] for r in body]
    n = len(header)
    sw = pdfmetrics.stringWidth
    # Minimum: the longest word of each column (bold header included).
    mins = []
    for i in range(n):
        ws = [sw(w, "DV", 8.6) for r in body if i < len(r) for w in re.sub(r"[`*]", "", r[i]).split()]
        ws += [sw(w, "DV-B", 8.6) for w in header[i].split()]
        mins.append(min(max(ws or [20]) + 12, width * 0.45))
    lens = [min(max(max(len(r[i]) if i < len(r) else 0 for r in rows), 6), 70) for i in range(n)]
    free = max(width - sum(mins), 0)
    widths = [mins[i] + free * lens[i] / sum(lens) for i in range(n)]
    if sum(widths) > width:
        widths = [w * width / sum(widths) for w in widths]
    t = Table(data, colWidths=widths, repeatRows=1)
    t.setStyle(TableStyle([
        ("BACKGROUND", (0, 0), (-1, 0), PURPLE),
        ("ROWBACKGROUNDS", (0, 1), (-1, -1), [colors.white, SOFT]),
        ("GRID", (0, 0), (-1, -1), 0.4, LINE),
        ("VALIGN", (0, 0), (-1, -1), "TOP"),
        ("LEFTPADDING", (0, 0), (-1, -1), 5),
        ("RIGHTPADDING", (0, 0), (-1, -1), 5),
        ("TOPPADDING", (0, 0), (-1, -1), 3),
        ("BOTTOMPADDING", (0, 0), (-1, -1), 4),
    ]))
    return t


def image(path, alt, width, md_dir):
    full = os.path.join(md_dir, path)
    if not os.path.exists(full):
        raise SystemExit(f"missing image: {full}")
    iw, ih = ImageReader(full).getSize()
    w = min(width, iw)
    h = ih * w / iw
    max_h = 15.5 * cm
    if h > max_h:
        w, h = w * max_h / h, max_h
    img = Image(full, w, h)
    framed = Table([[img]], colWidths=[w + 4])
    framed.setStyle(TableStyle([("BOX", (0, 0), (-1, -1), 0.6, LINE), ("LEFTPADDING", (0, 0), (-1, -1), 2), ("RIGHTPADDING", (0, 0), (-1, -1), 2)]))
    return KeepTogether([Spacer(1, 4), framed, Spacer(1, 3), Paragraph(inline(alt), S["caption"])])


def make_list(items, ordered):
    """items: list of (text, children(list of (text, children)), ordered_child)."""
    flow = []
    for text, kids, kids_ordered in items:
        parts = [Paragraph(inline(text), S["body"])]
        if kids:
            parts.append(make_list(kids, kids_ordered))
        flow.append(ListItem(parts, leftIndent=14, value=None))
    return ListFlowable(flow, bulletType="1" if ordered else "bullet", start="1" if ordered else "•",
                        bulletFontName="DV", bulletFontSize=9.5, bulletColor=PURPLE, leftIndent=14,
                        bulletDedent=12, spaceBefore=0, spaceAfter=4)


def parse(md_path):
    text = open(md_path, encoding="utf-8").read()
    meta = {}
    m = re.match(r"^---\n(.*?)\n---\n", text, re.S)
    if m:
        for line in m.group(1).splitlines():
            k, _, v = line.partition(":")
            meta[k.strip()] = v.strip()
        text = text[m.end():]
    return meta, text.splitlines()


def build(md_path, out_path):
    meta, lines = parse(md_path)
    md_dir = os.path.dirname(md_path)
    doc = Doc(out_path, meta)
    width = doc.width
    story = [Cover(meta), NextPageTemplate("body"), PageBreak()]
    toc = TableOfContents()
    toc.levelStyles = [S["toc1"]]
    toc.dotsMinLevel = 0

    i = 0
    para = []
    first_h1 = True

    def flush():
        nonlocal para
        if para:
            story.append(Paragraph(inline(" ".join(para)), S["body"]))
            para = []

    def list_block(start):
        """Parses consecutive list lines from `start`; returns (flowable, next index)."""
        def item_re(line):
            return re.match(r"^(\s*)([-*]|\d+\.)\s+(.*)$", line)

        entries = []
        j = start
        while j < len(lines):
            mm = item_re(lines[j])
            if mm:
                entries.append((len(mm.group(1)), mm.group(2)[0].isdigit(), mm.group(3)))
                j += 1
            elif lines[j].startswith("   ") and lines[j].strip() and entries:
                ind, o, t = entries[-1]
                entries[-1] = (ind, o, t + " " + lines[j].strip())
                j += 1
            else:
                break

        def nest(k, level):
            items = []
            ordered = entries[k][1]
            while k < len(entries) and entries[k][0] >= level:
                ind, o, t = entries[k]
                if ind > level:
                    break
                k += 1
                kids, kids_ordered = [], False
                if k < len(entries) and entries[k][0] > level:
                    kids_ordered = entries[k][1]
                    kids, k = nest(k, entries[k][0])
                items.append((t, kids, kids_ordered))
            return (items if level == entries[0][0] or True else items), k

        items, _ = nest(0, entries[0][0])
        return make_list(items, entries[0][1]), j

    while i < len(lines):
        line = lines[i]
        if line.startswith("# "):
            flush()
            title = line[2:].strip()
            if not first_h1:
                # Sections start on a new page only after the front matter
                # and when little room is left.
                story.append(PageBreak() if re.match(r"^(2|3|4|21|24|29|33|37)\.", title) else CondPageBreak(7 * cm))
                story.append(Spacer(1, 6))
            first_h1 = False
            story.append(Paragraph(html.escape(title), S["h1"]))
            if re.match(r"^3\.\s+Índice", title):
                story.append(toc)
                # skip the placeholder paragraph of the source
                i += 1
                while i < len(lines) and not lines[i].startswith("# "):
                    i += 1
                continue
            i += 1
        elif line.startswith("```"):
            flush()
            j = i + 1
            code = []
            while j < len(lines) and not lines[j].startswith("```"):
                code.append(lines[j])
                j += 1
            wrapped = []
            for c in code:
                while len(c) > 92:
                    wrapped.append(c[:92] + " \\")
                    c = "    " + c[92:]
                wrapped.append(c)
            pre = Preformatted("\n".join(wrapped), S["code"])
            box = Table([[pre]], colWidths=[width])
            box.setStyle(TableStyle([("BACKGROUND", (0, 0), (-1, -1), SOFT), ("BOX", (0, 0), (-1, -1), 0.5, LINE),
                                     ("LEFTPADDING", (0, 0), (-1, -1), 8), ("TOPPADDING", (0, 0), (-1, -1), 6), ("BOTTOMPADDING", (0, 0), (-1, -1), 6)]))
            story += [box, Spacer(1, 8)]
            i = j + 1
        elif line.startswith("|"):
            flush()
            rows = []
            while i < len(lines) and lines[i].startswith("|"):
                cells = [c.strip() for c in lines[i].strip().strip("|").split("|")]
                if not all(re.fullmatch(r":?-{3,}:?", c) for c in cells):
                    rows.append(cells)
                i += 1
            story += [table(rows, width), Spacer(1, 8)]
        elif re.match(r"^!\[(.*?)\]\((.*?)\)", line):
            flush()
            mm = re.match(r"^!\[(.*?)\]\((.*?)\)", line)
            story.append(image(mm.group(2), mm.group(1), width, md_dir))
            i += 1
        elif re.match(r"^\s*([-*]|\d+\.)\s+", line):
            flush()
            fl, i = list_block(i)
            story.append(fl)
        elif line.startswith(">"):
            flush()
            q = []
            while i < len(lines) and lines[i].startswith(">"):
                q.append(lines[i].lstrip("> ").strip())
                i += 1
            p = Paragraph(inline(" ".join(q)), S["quote"])
            box = Table([[p]], colWidths=[width])
            box.setStyle(TableStyle([("BACKGROUND", (0, 0), (-1, -1), colors.HexColor("#fff7ed")), ("LINEBEFORE", (0, 0), (0, -1), 3, colors.HexColor("#d97706")),
                                     ("LEFTPADDING", (0, 0), (-1, -1), 8), ("TOPPADDING", (0, 0), (-1, -1), 6), ("BOTTOMPADDING", (0, 0), (-1, -1), 6)]))
            story += [box, Spacer(1, 8)]
        elif not line.strip():
            flush()
            i += 1
        else:
            para.append(line.strip())
            i += 1
    flush()
    doc.multiBuild(story)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--md", default=os.path.join(ROOT, "docs/WorkShell_Documentation_ES.md"))
    ap.add_argument("--out", default=os.path.join(ROOT, "docs/WorkShell_Documentation_ES.pdf"))
    a = ap.parse_args()
    build(a.md, a.out)
    print(f"{a.out} ({datetime.now():%Y-%m-%d %H:%M})")
