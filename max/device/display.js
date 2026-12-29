// Max 9 v8ui. Only the display and editing run here. Live's audio clock
// and parameter automation go straight to rustel.player~.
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
let expanded = false, hostRunning = false, previewing = false, tailing = false;
let peaks = Array(16).fill(0), ranges = [], failure = "";
const visible = 5, left = 33, cellWidth = 8, rowHeight = 17, trackY = 32;
const trackHeight = visible * rowHeight;
let topLine = 0, manualPage = false, wheelRemainder = 0, grab = null;
let shownSource, wrapped = [];
let recallError = "";

function follow() {
    manualPage = false;
    wheelRemainder = 0;
    grab = null;
}

function scoreLines() {
    const source = bank[selected];
    if (source !== shownSource) {
        shownSource = source;
        wrapped = rows(source);
        topLine = Math.min(topLine, Math.max(0, wrapped.length - visible));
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
    follow();
    topLine = 0;
    ranges = [];
    g.redraw();
}

function transport(playing, position, bpm, host, preview, tail, open) {
    expanded = !!open;
    const changed = !!host !== hostRunning;
    if (changed || !!playing !== active) follow();
    if (changed) {
        owner.getnamed("play").hidden = host ? 0 : 1;
        owner.getnamed("preview").hidden = host ? 1 : 0;
    }
    // A second stop cuts the outgoing sound while it is still ringing.
    if (changed || !!preview !== previewing || !!tail !== tailing)
        owner.getnamed("preview").message("set", !host && (preview || tail) ? 1 : 0);
    hostRunning = !!host;
    previewing = !!preview;
    tailing = !!tail;
    active = !!playing;
    beat = position;
    tempo = bpm;
}

function expand(index, offset, y = -1) {
    const rgb = name => max.getcolor(name).slice(0, 3);
    outlet(0, "expand", index + 1, offset, ...rgb("live_lcd_bg"),
        ...rgb("live_lcd_control_fg"), ...rgb("live_lcd_control_fg_alt"), y, bank[index]);
}

function report(kind, ...args) {
    if (kind === "state") {
        transport(...args);
        failure = "";
    } else if (kind === "toggle") {
        if (hostRunning) owner.getnamed("play").message("int", active ? 0 : 1);
        else outlet(0, "preview", previewing || tailing ? 0 : 1);
    } else if (kind === "edited" || kind === "choose") {
        const slot = args[0];
        if (!Number.isInteger(slot) || slot < 1 || slot > bank.length) return;
        if (kind === "edited") commit(slot - 1, args[1]);
        else {
            owner.getnamed("pattern").message("int", slot);
            expand(slot - 1, -1);
        }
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
    finish();
    commit(index, value);
}

function commit(index, value) {
    const source = String(value ?? "").replace(/\r\n?/g, "\n");
    if (source === bank[index]) return;
    recallError = "";
    bank[index] = source;
    if (index === selected) ranges = [];
    send(index);
    outlet(1, "v1_" + encodeURIComponent(JSON.stringify(bank)));
    g.redraw();
}

function scrollTo(row) {
    manualPage = true;
    topLine = Math.max(0, Math.min(Math.round(row), wrapped.length - visible));
    g.redraw();
}

function onwheel(x, y, scrollx, scrolly) {
    if (editing >= 0 || !scrolly || scoreLines().length <= visible) return;
    if (wheelRemainder * scrolly > 0) wheelRemainder = 0;
    wheelRemainder -= Math.max(-3, Math.min(3, scrolly));
    const rows = Math.trunc(wheelRemainder);
    wheelRemainder -= rows;
    if (rows) scrollTo(topLine + rows);
}

function thumb() {
    const height = Math.max(12, trackHeight * visible / wrapped.length);
    const step = (trackHeight - height) / (wrapped.length - visible);
    return {height, step, y: trackY + topLine * step};
}

function ondrag(x, y, button) {
    if (grab === null) return;
    if (!button) grab = null;
    else if (scoreLines().length > visible) scrollTo((y - trackY - grab) / thumb().step);
}

function insertion(x, y) {
    const at = Math.max(0, Math.min(visible - 1, Math.floor((y - trackY) / rowHeight)));
    const line = scoreLines()[topLine + at];
    if (!line) return bank[selected].length;
    const column = Math.max(0, Math.floor((x - left) / cellWidth));
    return column < line.cells.length ? line.cells[column][2] : line.end;
}

function onclick(x, y) {
    const editor = owner.getnamed("editor");
    grab = null;
    if (editing >= 0) {
        if (y < 30 && x > 476) editor.message("bang");
        else if (y < 30 && x > 415) finish();
    } else if (y >= 28 && y < 121) {
        if (x >= 515 && scoreLines().length > visible) {
            const bar = thumb();
            grab = y >= bar.y && y <= bar.y + bar.height ? y - bar.y : bar.height / 2;
            scrollTo((y - trackY - grab) / bar.step);
        } else expand(selected, insertion(x, y), y);
    } else if (y < 27 && x >= 406 && x < 454 && scoreLines().length > visible) {
        scrollTo(topLine + (x < 430 ? -visible : visible));
    } else if (y < 27 && x < 100) {
        if (expanded) outlet(0, "collapse");
        else expand(selected, -1, y);
    } else if (y < 27 && x >= 460) {
        outlet(0, "collapse");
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

// Rust's event spans count UTF-8 bytes. The native editor counts UTF-16
// code units. Soft wrapping consumes neither.
function rows(source) {
    const tokens = /((?:\/\/|--)[^\n]*)|("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')|(\$:?|[a-zA-Z_]\w*(?=\s*\()|\b\d+(?:\.\d+)?)/g;
    let token = tokens.exec(source);
    let number = 1, line = {cells: [], end: 0, number};
    const lines = [line];
    let offset = 0;
    for (const ch of source) {
        const n = line.cells.length;
        if (ch === "\n" || n >= 60 || (n > 30 && ch === "." && line.cells[n-1][0] === ")")) {
            line = {cells: [], end: line.end, number: ch === "\n" ? ++number : 0};
            lines.push(line);
        }
        if (ch !== "\n") {
            if (token && line.end >= tokens.lastIndex) token = tokens.exec(source);
            const color = !token || token.index > line.end ? 0 : token[1] ? 1 : token[2] ? 2 : 3;
            line.cells.push([ch, offset, line.end, color]);
        }
        line.end += ch.length;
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
    // Live already supplies a device title. Keep the skull and give the
    // editor its own disclosure control with a generous click target.
    g.set_source_rgba(expanded ? alt : dim);
    g.ellipse(7, 6, 15, 15);
    g.fill();
    g.set_source_rgba(bg);
    g.set_line_width(1.5);
    g.move_to(11, expanded ? 12 : 15);
    g.line_to(14.5, expanded ? 15.5 : 11.5);
    g.line_to(18, expanded ? 12 : 15);
    g.stroke();
    for (let y = 0; y < logo.length; y++) {
        for (let x = 0; x < 19; x++) {
            const pixel = logo[y][x];
            if (pixel !== ".") fill(x+29, y+5, 1, 1, pixel === "B" ? accent : fg);
        }
    }
    label(55, 18, "Editor", expanded ? alt : fg, 12);
    fill(101, 6, 1, 15, line);
    label(114, 18, tempo ? tempo.toFixed(1) + " BPM" : "Waiting", dim);
    for (let i = 0; i < 4; i++) {
        fill(188 + i * 12, 12, 9, 4, active && (Math.floor(beat) % 4) === i ? accent : line);
    }
    if (editing >= 0) {
        label(248, 18, "Editing Pattern " + (editing + 1), alt);
        label(428, 18, "Cancel", fg);
        fill(477, 5, 47, 18, alt);
        label(486, 18, "Apply", bg);
    } else {
        if (previewing) label(248, 18, "Preview", alt);
        else if (tailing && !active) label(248, 18, "Tail", dim);
        fill(460, 5, 65, 18, line);
        label(468, 18, "Edit Inline", fg);
    }
    fill(0, 27, 532, 1, line);
    if (editing < 0) {
        const lines = scoreLines();
        if (lines.length > visible) {
            if (ranges.length && !manualPage) {
                const current = lines.findIndex(row => row.cells.some(cell => lit(cell[1])));
                if (current >= 0 && current < topLine) topLine = current;
                if (current >= topLine + visible) topLine = current - visible + 1;
            }
            label(414, 18, "↑", topLine > 0 ? fg : dim, 14);
            label(438, 18, "↓", topLine + visible < lines.length ? fg : dim, 14);
            const bar = thumb();
            fill(519, trackY, 7, trackHeight, line);
            fill(519, bar.y, 7, bar.height, manualPage ? alt : dim);
        }
        if (!bank[selected]) label(34, 51, "Click to write a pattern", dim, 13, "Menlo");
        for (let i = 0; i < visible && i + topLine < lines.length; i++) {
            const {number, cells} = lines[i + topLine];
            const y = 45 + rowHeight * i;
            if (number) label(25 - 6 * String(number).length, y, number, dim, 10, "Menlo");
            const palette = [fg, dim, alt, accent];
            for (let j = 0; j < cells.length; j++) {
                const [ch, pos, , color] = cells[j];
                const x = left + cellWidth*j;
                const on = lit(pos);
                if (on) fill(x, y-12, cellWidth, 16, alt);
                label(x, y, ch, on ? bg : palette[color], 13, "Menlo");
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
        const h = Math.round(15 * peaks[i]);
        fill(x, 131, 3, 15, line);
        if (h) fill(x, 146-h, 3, h, alt);
        label(x+8, 143, i, h ? fg : dim, 10);
    }
}
