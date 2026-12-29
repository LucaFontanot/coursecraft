#!/usr/bin/env python3
"""Remake the README pictures: docs/screenshots/*.jpg and tour.gif.

    cargo build -p coursecraft-cli
    python3 scripts/readme_media.py [--cli target/debug/coursecraft-cli] [--keep-shots | --only charts,video]

Needs Pillow and ffmpeg. The pictures come from `snapshot-editor`, `snapshot-player` and
`render`, so nothing opens on the screen. Shots are kept in target/readme-media.
"""
import argparse
import json
import re
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
WORK = ROOT / "target" / "readme-media"
DOCS = ROOT / "docs" / "screenshots"
FONTS = ROOT / "crates" / "media" / "fonts"
HABITS = ROOT / "examples" / "healthy-habits" / "course.json"
DESIGNS = ROOT / "examples" / "slide-designs" / "course.json"
CHARTS = WORK / "charts" / "course.json"
LANGUAGES = WORK / "languages" / "course.json"
PACKS = ["atlas", "signal", "orchard", "harbour", "kite", "ledger"]

# name: (course, arguments of snapshot-editor)
EDITOR = {
    "editor-dark": (HABITS, "--theme dark"),
    "editor-light": (HABITS, "--theme light"),
    "designs": (DESIGNS, "--theme light --slide slide5 --window slide-designs"),
    "charts": (CHARTS, "--theme light --slide team_charts --object minutes"),
    "lang-hi": (HABITS, "--theme light --language hi"),
    "lang-kn": (HABITS, "--theme dark --language kn"),
    "lang-ar": (HABITS, "--theme light --language ar"),
    "lang-ja": (HABITS, "--theme dark --language ja"),
    "lang-it": (HABITS, "--theme light --language it"),
    "interactions": (HABITS, "--theme dark --slide habits --window interaction-gallery"),
    "markers": (HABITS, "--theme light --slide desk"),
    "states": (HABITS, "--theme dark --slide habits --object h_card_move --bottom states"),
    "triggers": (HABITS, "--theme light --slide scenario --bottom triggers"),
    "trigger-dialog": (HABITS, "--theme light --slide scenario --window trigger-editor"),
    "question": (HABITS, "--theme light --slide q1 --bottom question"),
    "animate": (HABITS, "--theme dark --slide habits --object h_title --inspector animate"),
    "video": (HABITS, "--theme dark --slide video --object v_video"),
    "player-window": (HABITS, "--theme dark --window player"),
    "translations": (LANGUAGES, "--theme light --window translations"),
    "publish": (HABITS, "--theme light --window publish"),
    "why": (HABITS, "--theme dark --window why --size 1000x625"),
    "slide-size": (HABITS, "--theme light --window slide-size"),
}
# The first slide of the sample course in two more languages, for the Translations window.
SPANISH = {
    "course/title": "Hábitos saludables en el trabajo",
    "scene/sc_welcome/title": "Bienvenida",
    "slide/welcome/title": "Bienvenida",
    "slide/welcome/notes": "Te damos la bienvenida a Hábitos saludables en el trabajo. En unos quince minutos "
        "aprenderás pequeños hábitos para que cada jornada sea más tranquila.",
    "slide/welcome/object/w_hero/alt": "Una mujer se estira feliz junto a un escritorio alto con el sol de la mañana",
    "slide/welcome/object/w_eyebrow/text": "SERIE BIENESTAR  ·  UN EJEMPLO DE COURSECRAFT",
    "slide/welcome/object/w_title/text": "Hábitos saludables\nen el trabajo",
    "slide/welcome/object/w_sub/text":
        "Pequeños cambios al moverte, respirar y conectar suman días más tranquilos y centrados.",
    "slide/welcome/object/w_start/label": "Empezar el curso  →",
    "slide/welcome/object/w_chip/text": "15 min  ·  3 lecciones  ·  test",
    "slide/welcome/object/w_hint/text": "Pulsa Intro para empezar",
    "slide/welcome/object/w_listen/label": "Escuchar otra vez",
    "slide/welcome/object/w_pause/label": "Pausa",
}
HINDI = {
    "course/title": "काम पर हेल्दी आदतें",
    "scene/sc_welcome/title": "स्वागत",
    "slide/welcome/title": "स्वागत",
    "slide/welcome/object/w_title/text": "काम पर\nहेल्दी आदतें",
    "slide/welcome/object/w_sub/text": "चलने, साँस लेने और लोगों से जुड़ने में छोटे बदलाव दिन को शांत और फ़ोकस्ड बनाते हैं।",
    "slide/welcome/object/w_start/label": "कोर्स शुरू करें  →",
    "slide/welcome/object/w_chip/text": "15 मिनट  ·  3 लेसन  ·  क्विज़",
    "slide/welcome/object/w_hint/text": "शुरू करने के लिए Enter दबाएँ",
    "slide/welcome/object/w_listen/label": "फिर से सुनें",
    "slide/welcome/object/w_pause/label": "रोकें",
}
# name: (slide, player state)
PLAYER = {
    "player-title": ("welcome", "playing"),
    "player-flip-cards": ("myth", "playing"),
    "player-quiz": ("q1", "playing"),
    "player-menu": ("habits", "drawer"),
    "player-finish": ("finish", "playing"),
}


def chart_course():
    """The sample course with one more slide, which holds two charts."""
    course = json.loads(HABITS.read_text())
    slide = next(s for sc in course["scenes"] for s in sc["slides"] if s["id"] == "habits")
    keep = {"h_eyebrow_rule", "h_eyebrow", "h_title", "h_hint"}
    objects = [json.loads(json.dumps(o)) for o in slide["objects"] if o["id"] in keep]
    words = {
        "h_eyebrow": "SAMPLE DATA",
        "h_title": "Four weeks of small habits",
        "h_hint": "How a team of twelve spent its breaks.",
    }
    for o in objects:
        if o["id"] in words:
            o["kind"]["text"] = words[o["id"]]
            o["kind"].pop("runs", None)
        o["timing"] = {"start_ms": 0}
        o.pop("animations", None)
        o["id"] = "c_" + o["id"]
    chart = {"type": "chart", "show_values": True}
    objects.append({
        "id": "minutes", "name": "Minutes moved", "timing": {"start_ms": 0},
        "frame": {"x": 88, "y": 190, "w": 620, "h": 440},
        "kind": {**chart, "chart_kind": "column", "title": "Minutes moved a day",
                 "categories": ["Week 1", "Week 2", "Week 3", "Week 4"],
                 "series": [
                     {"name": "Morning", "values": [6, 11, 15, 19], "color": "#2F6F6A"},
                     {"name": "Afternoon", "values": [4, 9, 14, 22], "color": "#E8775A"}]},
    })
    objects.append({
        "id": "share", "name": "Favourite break", "timing": {"start_ms": 0},
        "frame": {"x": 748, "y": 190, "w": 444, "h": 440},
        "kind": {**chart, "chart_kind": "doughnut", "title": "Favourite break",
                 "number_format": "percent", "categories": ["Walk", "Stretch", "Breathe"],
                 "series": [{"name": "Share", "values": [45, 35, 20], "color": "#2F6F6A",
                             "point_colors": ["#2F6F6A", "#E8775A", "#A8C3B1"]}]},
    })
    slide = {"id": "team_charts", "title": "Four weeks of small habits", "duration_ms": 8000,
             "background": slide["background"], "objects": objects}
    course["scenes"][0]["slides"].append(slide)
    CHARTS.parent.mkdir(parents=True, exist_ok=True)
    CHARTS.write_text(json.dumps(course))
    media = CHARTS.parent / "media"
    if not media.exists():
        media.symlink_to(HABITS.parent / "media")


def language_course(cli):
    """A course of the sample's first slide, in Spanish and most of the way in Hindi."""
    course = json.loads(HABITS.read_text())
    course["scenes"] = course["scenes"][:1]
    course["banks"] = []
    course["masters"] = []
    slides = course["scenes"][0]["slides"]
    del slides[1:]
    slides[0].pop("triggers", None)
    for o in slides[0]["objects"]:
        o.pop("triggers", None)
    plain = WORK / "one-slide" / "course.json"
    plain.parent.mkdir(parents=True, exist_ok=True)
    plain.write_text(json.dumps(course))
    media = plain.parent / "media"
    if not media.exists():
        media.symlink_to(HABITS.parent / "media")
    steps = []
    for tag, texts in (("es", SPANISH), ("hi", HINDI)):
        steps.append({"command": "language.add", "params": {"language": tag, "parts": ["slides"]}})
        steps += [{"command": "language.set_text", "params": {"language": tag, "id": key, "text": text}}
                  for key, text in texts.items()]
    script = WORK / "languages.script.json"
    script.write_text(json.dumps(steps))
    subprocess.run([cli, "run", str(plain), str(script), "-o", str(LANGUAGES)],
                   check=True, stdout=subprocess.DEVNULL)


def shoot(cli, only=None):
    chart_course()
    language_course(cli)
    jobs = []
    for name, (course, args) in EDITOR.items():
        jobs.append((name, ["snapshot-editor", str(course), *args.split()]))
    for name, (slide, state) in PLAYER.items():
        jobs.append((name, ["snapshot-player", str(HABITS), "--slide", slide, "--state", state,
                            "--scale", "1.25"]))

    def one(job):
        name, args = job
        done = subprocess.run([cli, *args, "-o", str(WORK / f"{name}.png")],
                              capture_output=True, text=True)
        return f"{name}: {done.stderr.strip()}" if done.returncode else None

    def pack(key):
        folder = WORK / f"pack-{key}"
        folder.mkdir(exist_ok=True)
        course = folder / "course.json"
        for args in (["apply-pack", str(DESIGNS), f"builtin:{key}", "-o", str(course)],
                     ["render", str(course), "--slide", "slide2", "--mode", "player",
                      "-o", str(WORK / f"pack-{key}.png")]):
            done = subprocess.run([cli, *args], capture_output=True, text=True)
            if done.returncode:
                return f"pack {key}: {done.stderr.strip()}"
        return None

    packs = PACKS
    if only:
        jobs = [j for j in jobs if j[0] in only]
        packs = [k for k in PACKS if f"pack-{k}" in only]
    with ThreadPoolExecutor(4) as pool:
        failed = [e for e in [*pool.map(one, jobs), *pool.map(pack, packs)] if e]
    if failed:
        sys.exit("\n".join(failed))


def shot(name, size=(1600, 1000)):
    return Image.open(WORK / f"{name}.png").convert("RGB").resize(size, Image.LANCZOS)


def split(left, right):
    """Two shots of the same screen, joined on a slant."""
    a, b = shot(left), shot(right)
    w, h = a.size
    mask = Image.new("L", (w, h), 0)
    ImageDraw.Draw(mask).polygon([(w * 0.56, 0), (w, 0), (w, h), (w * 0.44, h)], fill=255)
    a.paste(b, (0, 0), mask)
    ImageDraw.Draw(a).line([(w * 0.56, 0), (w * 0.44, h)], fill="#E8775A", width=5)
    return a


def packs_sheet():
    """The same slide in the six built-in packs, three in a row."""
    gap, cw = 32, 490
    ch = cw * 9 // 16
    sheet = Image.new("RGB", (3 * cw + 4 * gap, 2 * ch + 3 * gap), "#EEF1F0")
    for i, key in enumerate(PACKS):
        x, y = gap + (i % 3) * (cw + gap), gap + (i // 3) * (ch + gap)
        sheet.paste(Image.open(WORK / f"pack-{key}.png").convert("RGB").resize((cw, ch), Image.LANCZOS), (x, y))
        ImageDraw.Draw(sheet).rectangle([x, y, x + cw, y + ch], outline="#C9D3D0")
    return sheet


def languages_sheet(size=(1600, 1000)):
    """The ribbon in five languages, one under the other."""
    names = ["lang-hi", "lang-ar", "lang-kn", "lang-ja", "lang-it"]
    w, h = size
    band = h // len(names)
    sheet = Image.new("RGB", size, "#0F2B28")
    for i, name in enumerate(names):
        sheet.paste(shot(name).crop((0, 0, w, band - 6)), (0, i * band + 3))
    return sheet


def docs_pictures():
    out = {
        "editor": shot("editor-dark"),
        "editor-dark-light": split("editor-dark", "editor-light"),
        "languages": languages_sheet(),
        "language-hindi": shot("lang-hi"),
        "language-arabic": shot("lang-ar"),
        "translations": shot("translations"),
        "slide-designs": shot("designs"),
        "theme-packs": packs_sheet(),
        "charts": shot("charts"),
        "interactions-gallery": shot("interactions"),
        "markers": shot("markers"),
        "states": shot("states"),
        "triggers": shot("triggers"),
        "trigger-dialog": shot("trigger-dialog"),
        "quiz-editor": shot("question"),
        "animate": shot("animate"),
        "video": shot("video"),
        "why": shot("why"),
        "slide-size": shot("slide-size"),
        "player-window": shot("player-window"),
        "publish": shot("publish"),
    }
    for name in PLAYER:
        out[name] = shot(name, (1600, 900))
    for old in DOCS.glob("*.jpg"):
        if old.stem not in out:
            old.unlink()
    for name, picture in out.items():
        picture.save(DOCS / f"{name}.jpg", quality=84, optimize=True, progressive=True)


# ---------------------------------------------------------------- the tour

W, H = 1200, 800  # drawn at this size, saved at OUT_W
OUT_W = 1000
FPS = 12
INK, CORAL, SOFT = "#FFFFFF", "#E8775A", "#A9C9C2"


def font(name, size):
    return ImageFont.truetype(str(FONTS / name), size)


def ground():
    """A quiet dark teal, lighter at the top."""
    im = Image.new("RGB", (1, H))
    for y in range(H):
        t = y / H
        im.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip((28, 72, 67), (15, 42, 39))))
    return im.resize((W, H))


def card(title, line, picture, tag=None):
    """A heading over the whole picture, which sits in the middle of the room below it."""
    im = ground()
    d = ImageDraw.Draw(im)
    d.rectangle([80, 32, 84, 90], fill=CORAL)
    d.text((102, 25), title, font=font("Inter-Bold.ttf", 33), fill=INK)
    d.text((102, 68), line, font=font("Inter-Regular.ttf", 19), fill=SOFT)
    w = 1040
    h = round(picture.height * w / picture.width)
    picture = picture.resize((w, h), Image.LANCZOS)
    x, y = (W - w) // 2, 112 + (650 - h) // 2
    shade = Image.new("L", (W, H), 0)
    ImageDraw.Draw(shade).rounded_rectangle([x - 4, y + 2, x + w + 4, y + h + 8], 14, fill=120)
    im.paste((6, 20, 18), (0, 0), shade.filter(ImageFilter.GaussianBlur(12)))
    mask = Image.new("L", (w, h), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, w, h], 12, fill=255)
    im.paste(picture, (x, y), mask)
    if tag:
        f = font("Inter-Bold.ttf", 20)
        tw = d.textlength(tag, font=f)
        d = ImageDraw.Draw(im)
        d.rounded_rectangle([W - 80 - tw - 36, 40, W - 80, 80], 20, fill=CORAL)
        d.text((W - 80 - tw - 18, 60), tag, font=f, fill="#1B1210", anchor="lm")
    return im


def plate(title, line, small):
    im = ground()
    icon = Image.open(ROOT / "apps/coursecraft/icons/coursecraft-1024.png").convert("RGBA").resize((132, 132), Image.LANCZOS)
    im.paste(icon, (W // 2 - 66, 212), icon)
    d = ImageDraw.Draw(im)
    d.text((W // 2, 412), title, font=font("Inter-Bold.ttf", 62), fill=INK, anchor="mm")
    d.text((W // 2, 474), line, font=font("Inter-Regular.ttf", 24), fill=SOFT, anchor="mm")
    d.rectangle([W // 2 - 24, 512, W // 2 + 24, 516], fill=CORAL)
    d.text((W // 2, 554), small, font=font("Inter-Regular.ttf", 19), fill=SOFT, anchor="mm")
    return im


def ease(t):
    return t * t * (3 - 2 * t)


def fade(a, b, frames=3):
    return [Image.blend(a, b, ease((i + 1) / (frames + 1))) for i in range(frames)]


def wipe(a, b, frames=7):
    out = []
    for i in range(frames):
        x = round(W * ease((i + 1) / (frames + 1)))
        im = b.copy()
        im.paste(a.crop((x, 0, W, H)), (x, 0))
        ImageDraw.Draw(im).rectangle([x - 2, 112, x + 1, 762], fill=CORAL)
        out.append(im)
    return out


def tour():
    version = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M)[1]
    s = lambda name: shot(name)
    p = lambda name: shot(name, (1600, 900))
    lang = ("The editor in 26 languages", "Change it any time. Arabic and Urdu run right to left.")
    # (picture, seconds, how the next one comes in)
    scenes = [
        (plate("CourseCraft", "Open-source eLearning authoring for macOS, Windows and Linux", f"Version {version}"), 1.8, fade),
        (card("A visual editor for real courses", "Slides, layers, a timeline and every property in one place.", s("editor-dark")), 2.4, wipe),
        (card("Dark or light", "The whole editor in both themes.", s("editor-light")), 1.8, fade),
        (card(*lang, s("lang-hi"), "Hindi"), 1.8, wipe),
        (card(*lang, s("lang-ar"), "Arabic"), 1.8, wipe),
        (card(*lang, s("lang-ja"), "Japanese"), 1.8, wipe),
        (card(*lang, s("lang-it"), "Italian"), 1.6, fade),
        (card("One course, several languages", "Translate it in one window. Learners choose theirs.", s("translations")), 2.4, fade),
        (card("Twenty slide designs", "Switch the design and keep your words and pictures.", s("designs")), 2.4, fade),
        (card("Theme packs", "Colours, fonts and designs in one file. Six are built in.", packs_sheet()), 2.4, fade),
        (card("Charts you can edit", "Columns, bars, lines, pies and doughnuts, read out to screen readers.", s("charts")), 2.4, fade),
        (card("Ready-made interactions", "Flip cards, tabs, steps, timelines and more.", s("interactions")), 2.2, fade),
        (card("States for every object", "Hover, selected, visited and your own, edited on the canvas.", s("states")), 2.2, fade),
        (card("Triggers without code", "Pick an action and when it runs; the sentence writes itself.", s("trigger-dialog")), 2.2, fade),
        (card("Fourteen question types", "Feedback, attempts, question banks and review.", s("question")), 2.2, fade),
        (card("A player that fits your course", "Every setting beside a live preview.", s("player-window")), 2.2, fade),
        (card("Clear for learners", "Works with a keyboard, a screen reader and touch.", p("player-flip-cards")), 2.0, fade),
        (card("Publish to any LMS", "SCORM 1.2, SCORM 2004, cmi5, xAPI, LTI 1.3, web or MP4.", s("publish")), 2.4, fade),
        (plate("Free and open source", "Download for macOS, Windows and Linux", "github.com/ad1-kamath/coursecraft"), 2.4, None),
    ]
    frames = WORK / "frames"
    shutil.rmtree(frames, ignore_errors=True)
    frames.mkdir(parents=True)
    listing, n = [], 0

    def add(im, seconds):
        nonlocal n
        path = frames / f"{n:04}.png"
        im.save(path)
        listing.append(f"file '{path}'\nduration {seconds:.4f}")
        n += 1

    for i, (im, seconds, enter) in enumerate(scenes):
        add(im, seconds)
        if enter and i + 1 < len(scenes):
            for between in enter(im, scenes[i + 1][0]):
                add(between, 1 / FPS)
    listing.append(f"file '{frames / f'{n - 1:04}.png'}'")
    (WORK / "tour.txt").write_text("\n".join(listing))
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "concat", "-safe", "0", "-i", str(WORK / "tour.txt"),
                    "-filter_complex",
                    f"[0:v]scale={OUT_W}:-2:flags=lanczos,split[a][b];[a]palettegen=max_colors=192:stats_mode=full[p];"
                    "[b][p]paletteuse=dither=none:diff_mode=rectangle",
                    "-fps_mode", "vfr", "-loop", "0", str(DOCS / "tour.gif")], check=True)
    size = (DOCS / "tour.gif").stat().st_size
    print(f"tour.gif: {size / 1e6:.1f} MB, {n} frames")


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--cli", default=str(ROOT / "target" / "debug" / "coursecraft-cli"))
    ap.add_argument("--keep-shots", action="store_true", help="use the shots of the last run")
    ap.add_argument("--only", help="take just these shots again, by name: animate,pack-atlas")
    args = ap.parse_args()
    WORK.mkdir(parents=True, exist_ok=True)
    if not args.keep_shots:
        shoot(args.cli, args.only.split(",") if args.only else None)
    docs_pictures()
    tour()


if __name__ == "__main__":
    main()
