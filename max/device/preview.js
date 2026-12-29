// A momentary preview control. Only the player's status sets its label.
inlets = 1;
outlets = 1;
mgraphics.init();
mgraphics.relative_coords = 0;
mgraphics.autofill = 0;

let disabled = false, action = "Play";

function report(kind, playing, beat, bpm, host, preview, tail) {
    if (kind !== "state") return;
    const next = host ? "Play" : preview ? "Stop" : tail ? "Cut" : "Play";
    if (next === action && !!host === disabled) return;
    disabled = !!host;
    action = next;
    mgraphics.redraw();
}

function onclick() {
    if (!disabled) outlet(0, "bang");
}

function paint() {
    const g = mgraphics;
    const bg = max.getcolor("live_lcd_bg");
    const fg = bg[1] < .5 ? [ .94, .94, .94, 1 ] : [ .1, .1, .1, 1 ];
    const on = action !== "Play";
    g.set_source_rgba(on ? max.getcolor("live_lcd_control_fg") : bg);
    g.rectangle(0, 0, 54, 19);
    g.fill();
    g.set_source_rgba(disabled ? fg.slice(0, 3).concat(.4) : on ? bg : fg);
    g.select_font_face("Arial");
    g.set_font_size(11);
    g.move_to((54 - g.text_measure(action)[0]) / 2, 13);
    g.show_text(action);
}
