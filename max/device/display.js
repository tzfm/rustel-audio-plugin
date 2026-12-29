// Max 9 v8ui. Only the display and editing run here. Live's audio clock
// and parameter automation go straight to rustel.audio~.
inlets = 1;
outlets = 2;
mgraphics.init();
mgraphics.relative_coords = 0;
mgraphics.autofill = 0;

const logo = /* LOGO */ null;
const first = /* FIRST */ null;
const g = mgraphics;
const owner = this.patcher;
let bank = Array(16).fill("");
bank[0] = first;
bank[1] = '$: note("f2 ~ c3 eb3").s("sine").orbit(0).gain(.35)\n$: note("~ ab4 ~ g4").s("triangle").orbit(2)\n  .decay(.14).sustain(0).gain(.28)';
bank[2] = 'note("d4 [f4 a4] ~ c5").s("sine")\n  .decay(.18).sustain(0).orbit(15).gain(.35)';
let selected = 0, editing = -1, active = false, beat = 0, tempo = 0;
let peaks = Array(16).fill(0), ranges = [], failure = "";
let topLine = 0, manualPage = false;
let shownSource, wrapped = [];
let recallError = "";

function scoreLines() {
    const source = bank[selected];
    if (source !== shownSource) {
        shownSource = source;
        wrapped = rows(source);
        manualPage = false;
        topLine = 0;
    }
    return wrapped;
}

function send(index) {
    outlet(0, "code", index + 1, bank[index]);
}

function bang() {
    for (let i = 0; i < bank.length; i++) send(i);
    g.redraw();
}

function scores(value) {
    if (typeof value !== "string" || !value.startsWith("v1_")) return;
    try {
        const loaded = JSON.parse(decodeURIComponent(value.slice(3)));
        if (!Array.isArray(loaded) || loaded.length !== 16 ||
            !loaded.every(s => typeof s === "string")) throw Error("Invalid score data");
        recallError = "";
        bank = loaded;
        bang();
    } catch (_) {
        recallError = "Could not read saved code";
    }
}

function pattern(value) {
    const next = Math.max(0, Math.min(15, Math.round(value) - 1));
    if (selected === next) return;
    selected = next;
    manualPage = false;
    topLine = 0;
    ranges = [];
    g.redraw();
}

function report(kind, ...args) {
    if (kind === "state") {
        if (args[0] !== active) manualPage = false;
        [active, beat, tempo] = args;
        failure = "";
    } else if (kind === "meters") {
        peaks = args.map((v, i) => Math.max(peaks[i] * .79, Math.min(1, Math.sqrt(v))));
    } else if (kind === "highlight") {
        ranges = args;
        g.redraw();
    } else if (kind === "error") {
        failure = String(args[0]);
        g.redraw();
    }
}

function finish() {
    owner.getnamed("editor").hidden = 1;
    editing = -1;
    ranges = [];
    g.redraw();
}

// textedit outputs a single symbol so quotes, commas and line breaks survive.
function text(value) {
    if (editing < 0) return;
    const index = editing;
    const source = String(value || "").replace(/\r\n?/g, "\n");
    finish();
    if (source === bank[index]) return;
    recallError = "";
    bank[index] = source;
    send(index);
    outlet(1, "v1_" + encodeURIComponent(JSON.stringify(bank)));
}

function onclick(x, y) {
    const editor = owner.getnamed("editor");
    if (editing >= 0) {
        if (y < 30 && x > 476) editor.message("bang");
        else if (y < 30 && x > 415) finish();
    } else if (y < 27 && x >= 326 && x < 469 && scoreLines().length > 5) {
        // Paging holds the selected lines until the next transport change.
        manualPage = true;
        const target = topLine + (x < 396 ? -5 : 5);
        topLine = Math.max(0, Math.min(target, wrapped.length - 5));
        g.redraw();
    } else if (y < 120 && (y > 27 || x > 476)) {
        editing = selected;
        editor.hidden = 0;
        editor.message("set", bank[selected]);
        editor.message("select");
        g.redraw();
    }
}

function fill(x, y, w, h, color) {
    g.set_source_rgba(color);
    g.rectangle(x, y, w, h);
    g.fill();
}

function label(x, y, str, color, size = 11, face = "Arial") {
    g.set_source_rgba(color);
    g.select_font_face(face);
    g.set_font_size(size);
    g.move_to(x, y);
    g.show_text(String(str));
}

// The compiler reports offsets in UTF-8 bytes. Wrap by display columns
// without modifying the text passed to the engine.
function rows(source) {
    const lines = [[]];
    let offset = 0;
    for (const ch of source) {
        if (ch === "\n") lines.push([]);
        else {
            let line = lines[lines.length - 1];
            if (line.length >= 60 || (line.length > 30 && ch === "." && line[line.length-1][0] === ")")) {
                line = [];
                lines.push(line);
            }
            line.push([ch, offset]);
        }
        offset += ch.length > 1 ? 4 : ch.charCodeAt(0) < 128 ? 1 : ch.charCodeAt(0) < 2048 ? 2 : 3;
    }
    return lines;
}

function lit(offset) {
    for (let i = 0; i < ranges.length; i += 2) {
        if (offset >= ranges[i] && offset < ranges[i+1]) return true;
    }
    return false;
}

function paint() {
    const bg = max.getcolor("live_lcd_bg");
    const fg = bg[1] < .5 ? [ .94, .94, .94, 1 ] : [ .1, .1, .1, 1 ];
    const accent = max.getcolor("live_lcd_control_fg");
    const alt = max.getcolor("live_lcd_control_fg_alt");
    const dim = fg.slice(0, 3).concat(.63);
    const line = fg.slice(0, 3).concat(.18);
    fill(0, 0, 532, 156, bg);
    for (let y = 0; y < logo.length; y++) {
        for (let x = 0; x < logo[y].length; x++) {
            const pixel = logo[y][x];
            if (pixel !== ".") fill(x+9, y+5, 1, 1, pixel === "B" ? accent : fg);
        }
    }
    label(111, 18, "P" + String((editing < 0 ? selected : editing) + 1).padStart(2,"0"), alt, 11, "Menlo");
    label(165, 18, tempo ? tempo.toFixed(1) + " BPM" : "Waiting", dim);
    for (let i = 0; i < 4; i++) {
        fill(250 + i * 15, 11, 12, 6, active && (Math.floor(beat) % 4) === i ? accent : line);
    }
    if (editing >= 0) label(433, 18, "Cancel", fg);
    fill(477, 5, 47, 18, editing < 0 ? line : alt);
    label(490, 18, editing < 0 ? "Edit" : "Apply", editing < 0 ? fg : bg);
    fill(0, 27, 532, 1, line);
    if (editing < 0) {
        const lines = scoreLines();
        if (lines.length > 5) {
            if (ranges.length && !manualPage) {
                const current = lines.findIndex(row => row.some(cell => lit(cell[1])));
                if (current >= 0 && (current < topLine || current >= topLine + 5))
                    topLine = Math.min(current, lines.length - 5);
            }
            label(343, 18, "Earlier", topLine > 0 ? fg : dim);
            label(416, 18, "Later", topLine + 5 < lines.length ? fg : dim);
        }
        if (!bank[selected]) label(34, 51, "Click to write a pattern", dim, 13, "Menlo");
        for (let i = 0; i < 5 && i + topLine < lines.length; i++) {
            const row = lines[i + topLine];
            const y = 47 + 17 * i;
            label(10, y, i + 1 + topLine, dim, 10, "Menlo");
            for (let j = 0; j < row.length; j++) {
                const [ch, pos] = row[j];
                const x = 33 + 8*j;
                const on = lit(pos);
                if (on) fill(x, y-12, 8, 16, alt);
                label(x, y, ch, on ? bg : /[()".]/.test(ch) ? accent : fg, 13, "Menlo");
            }
        }
    }
    fill(0, 121, 532, 1, line);
    if (failure || recallError) {
        label(10, 142, (recallError || failure).slice(0, 86), accent);
        return;
    }
    label(9, 143, "Orbits", dim);
    for (let i = 0; i < 16; i++) {
        const x = 54 + i*30;
        const h = Math.round(19 * peaks[i]);
        fill(x, 129, 5, 19, line);
        if (h) fill(x, 148-h, 5, h, alt);
        label(x+8, 143, i, h ? fg : dim, 10);
    }
}
