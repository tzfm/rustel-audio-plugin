// node --test max/device/test.mjs
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtempSync, readFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {test} from 'node:test';
import {fileURLToPath} from 'node:url';
import {runInNewContext} from 'node:vm';
import {gunzipSync} from 'node:zlib';

function build(...args) {
    const dir = mkdtempSync(join(tmpdir(), 'rustel device '));
    try {
        const script = fileURLToPath(new URL('build.mjs', import.meta.url));
        execFileSync(process.execPath, [script, dir, ...args], {cwd: dir, stdio: 'pipe'});
        return {
            device: readFileSync(join(dir, 'rustel.amxd')),
            display: readFileSync(join(dir, 'rustel.score.js'), 'utf8'),
            preview: readFileSync(join(dir, 'rustel.preview.js'), 'utf8')
        };
    } finally {
        rmSync(dir, {recursive: true, force: true});
    }
}
const {device, display, preview} = build();

test('both platforms use the same relative device and score with the native Max external', () => {
    const mac = build('macos-arm64');
    const windows = build('windows-x64');
    assert.deepEqual(device, process.platform === 'win32' ? windows.device : mac.device);
    const score = {name: 'rustel.score.js', type: 'TEXT', implicit: 1};
    function patch({device, display: script, preview: button}, player) {
        assert.equal(button, preview);
        assert.equal(script, display);
        assert.equal(device.readUInt32LE(28), device.length - 32);
        const {patcher: {dependency_cache, ...patcher}} = JSON.parse(device.subarray(32, -1));
        assert.deepEqual(dependency_cache, [player, score, {name: 'rustel.preview.js', type: 'TEXT', implicit: 1}]);
        return patcher;
    }
    assert.deepEqual(
        patch(mac, {name: 'rustel.player~.mxo', type: 'iLaX'}),
        patch(windows, {name: 'rustel.player~.mxe64', type: 'mx64'})
    );
    const example = readFileSync(new URL('../example/rustel Example.als', import.meta.url));
    const xml = gunzipSync(example).toString('utf8');
    const reference = xml.match(/<MxPatchRef\b.*?<\/MxPatchRef>/s)?.[0] ?? '';
    assert.match(reference, /<RelativePathType Value="3"/);
    assert.match(reference, /<RelativePath Value="Devices\/rustel\.amxd"/);
    assert.match(reference, /<Path Value=""/);
});

test('an unknown target cannot silently package the wrong external', () => {
    assert.throws(() => build('windows-x86'), /Unsupported Max device platform windows-x86/);
});

test('instrument header and patch byte count match the complete patch', () => {
    assert.equal(device.toString('ascii', 0, 4), 'ampf');
    assert.equal(device.readUInt32LE(4), 4);
    assert.equal(device.toString('ascii', 8, 16), 'iiiimeta');
    assert.equal(device.readUInt32LE(16), 4);
    assert.equal(device.readUInt32LE(20), 0);
    assert.equal(device.toString('ascii', 24, 28), 'ptch');
    assert.equal(device.readUInt32LE(28), device.length - 32);
    assert.equal(device.at(-1), 0);
    const {patcher} = JSON.parse(device.toString('utf8', 32, device.length - 1));
    assert.equal(patcher.project.amxdtype, 0x69696969);
    assert.equal(patcher.openinpresentation, 1);
});

test('patch routes transport, MIDI, automation and 17 stereo pairs to valid ports', () => {
    const {patcher} = JSON.parse(device.subarray(32, -1));
    const boxes = new Map(patcher.boxes.map(({box}) => [box.id, box]));
    assert.equal(boxes.size, patcher.boxes.length);
    const wires = new Set();
    for (const {patchline: {source: [from, port], destination: [to, input]}} of patcher.lines) {
        const edge = `${from}:${port}>${to}:${input}`;
        assert.ok(Number.isInteger(port) && port >= 0 && port < boxes.get(from)?.numoutlets, edge);
        assert.ok(Number.isInteger(input) && input >= 0 && input < boxes.get(to)?.numinlets, edge);
        assert.ok(!wires.has(edge), edge);
        wires.add(edge);
    }
    const check = edge => assert.ok(wires.has(edge), edge);
    assert.equal(boxes.get('player').text, 'rustel.player~ 16');
    assert.equal(boxes.get('out').text, 'plugout~ @chans 34');
    for (let i = 0; i < 34; i++) {
        assert.equal(boxes.get('player').outlettype[i], 'signal');
        check(`player:${i}>out:${i}`);
    }
    check('phase:0>player:0');
    check('player:34>report:0');
    check('player:35>noteout:0');
    const controls = ['pattern', 'play', 'tail', 'output', 'sync', 'route'];
    assert.deepEqual(Object.values(patcher.parameters).map(([name]) => name),
        ['Play', 'Output', 'Tail', 'Sync', 'Pattern', 'Route', 'Scores']);
    const preview = boxes.get('preview'), play = boxes.get('play');
    assert.equal(preview.parameter_enable, 0);
    assert.ok(!preview.hidden && play.hidden);
    assert.deepEqual(preview.presentation_rect, play.presentation_rect);
    assert.equal(play.maxclass, 'live.text');
    assert.equal(play.mode, 1);
    assert.equal(play.varname, 'play');
    assert.deepEqual(play.saved_attribute_attributes.valueof.parameter_initial, [1]);
    assert.equal(preview.maxclass, 'v8ui');
    assert.equal(preview.filename, 'rustel.preview.js');
    assert.ok(!boxes.has('editor'));
    assert.ok(!patcher.boxes.some(({box}) => box.maxclass === 'textedit'));
    check('report:0>preview:0');
    assert.equal(boxes.get('audition').text, 'report toggle');
    check('preview:0>audition:0');
    check('audition:0>display:0');
    const sources = {running: 'clock:0', tempo: 'clock:5', beat: 'clock:6', midi: 'notes:0'};
    assert.equal(boxes.get('ready').text, 'live.thisdevice');
    assert.equal(boxes.get('init').text, 't 1 b b b');
    check('ready:0>init:0');
    check('init:3>song:0');
    check('init:3>track:0');
    check('track:1>defer:0');
    check('defer:0>hide:0');
    check('hide:0>player:0');
    assert.equal(boxes.get('hide').text, 'collapse');
    check('init:2>scores:0');
    check('init:1>display:0');
    check('init:0>updates:0');
    assert.equal(boxes.get('song').text, 'live.path live_set');
    for (const [property, message] of Object.entries({loop: 'loop_enabled', loop_start: 'loop_start', loop_length: 'loop_length'})) {
        const id = 'observe-' + property;
        assert.equal(boxes.get(id).text, 'live.observer ' + property);
        check('song:0>' + id + ':1');
        sources[message] = id + ':0';
    }
    for (const id of controls) {
        assert.equal(boxes.get(id).parameter_enable, 1);
        assert.equal(patcher.parameters[id][0], boxes.get(id).saved_attribute_attributes.valueof.parameter_longname);
        sources[id] = id + ':0';
    }
    for (const [name, source] of Object.entries(sources)) {
        assert.equal(boxes.get('to-' + name).text, 'prepend ' + name);
        check(`${source}>to-${name}:0`);
        check(`to-${name}:0>player:0`);
    }
    check('display:1>scores:0');
    check('display:0>player:0');
    check('to-pattern:0>display:0');
    check('report:0>display:0');
    check('scores:0>read:0');
    check('read:0>display:0');
    const scores = boxes.get('scores');
    assert.equal(scores.text, 'pattr scores @thru 2');
    assert.deepEqual(scores.restore, [0]);
    assert.equal(scores.saved_object_attributes.parameter_enable, 1);
    assert.equal(scores.saved_attribute_attributes.valueof.parameter_type, 3);
    assert.equal(scores.saved_attribute_attributes.valueof.parameter_invisible, 1);
});

// Model only the Max messages crossing the display boundary.
function instance(os = 'macintosh') {
    const sent = [], highlighted = [], labels = [], changes = [];
    const faces = new Set();
    const pixels = [];
    const pattern = {
        message(name, value) {
            changes.push(['pattern', name, value]);
            if (name === 'int') ui.pattern(value);
        }
    };
    const colors = {
        live_lcd_bg: [0, 0, 0, 1],
        live_lcd_control_fg: [1, .5, 0, 1],
        live_lcd_control_fg_alt: [.2, .7, .9, 1]
    };
    const ui = {
        patcher: {getnamed(name) {
            assert.equal(name, 'pattern');
            return pattern;
        }},
        outlet: (...args) => sent.push(args),
        max: {os, getcolor: name => colors[name]},
        mgraphics: {
            init() {}, redraw() {}, fill() {},
            rectangle(x, y, w, h) {
                if (w === 1 && h === 1) pixels.push([x, y]);
            },
            select_font_face(face) { faces.add(face); },
            ellipse() {}, set_line_width() {}, line_to() {}, stroke() {},
            set_font_size() {}, move_to() {},
            set_source_rgba(color) { this.color = color; },
            show_text(text) {
                labels.push(text);
                if (this.color[0] === 0) highlighted.push(text);
            }
        }
    };
    runInNewContext(display, ui, {filename: 'rustel.score.js'});
    function frame() {
        labels.length = pixels.length = 0;
        ui.paint();
        return labels;
    }
    return {ui, sent, highlighted, frame, changes, faces, pixels};
}

test('the compact score only redraws when a poll changes visible feedback', () => {
    const {ui, frame} = instance('windows');
    let redraws = 0;
    ui.mgraphics.redraw = () => redraws++;
    const meters = Array(16).fill(0);
    function poll({open = 1, playing = 0, beat = 0, bpm = 120, ranges = []} = {}) {
        const before = redraws;
        ui.report('state', playing, beat, bpm, playing, 0, 0, open);
        ui.report('meters', ...meters);
        ui.report('highlight', ...ranges);
        return redraws - before;
    }
    assert.equal(poll(), 1);
    for (let i = 0; i < 100; ++i) assert.equal(poll(), 0);
    assert.equal(poll({open: 0}), 1);
    assert.equal(poll({open: 0, bpm: 132}), 1);
    assert.ok(frame().includes('132.0 BPM'));
    assert.equal(poll({playing: 1}), 1);
    assert.equal(poll({playing: 1, beat: .5}), 0);
    assert.equal(poll({playing: 1, beat: 1}), 1);
    const event = {playing: 1, beat: 1, ranges: [0, 1]};
    assert.equal(poll(event), 1);
    assert.equal(poll(event), 0);
    assert.equal(poll({...event, ranges: [1, 2]}), 1);
    assert.equal(poll(), 1);
    meters[15] = 1;
    assert.equal(poll(), 1);
    meters[15] = 0;
    assert.equal(poll(), 1); // Still visibly decaying.
    for (let i = 0; i < 20; ++i) poll();
    assert.equal(poll(), 0); // Below one pixel.
    ui.report('error', 'broken');
    assert.ok(frame().includes('broken'));
    assert.equal(poll(), 1);
    assert.ok(!frame().includes('broken'));
    assert.equal(poll(), 0);
});

test('panel code survives automation, a Set round trip and reopening at the selected slot', () => {
    const {ui, sent} = instance();
    const draft = 'note("a2 b2")\r\n  .gain(.2) // é, 🌙';
    ui.pattern(2);
    ui.report('edited', 16, draft);
    assert.deepEqual(sent[0], [0, 'code', 16, draft.replace('\r\n', '\n')]);
    assert.equal(sent[1][0], 1);
    const restored = instance();
    restored.ui.scores(sent[1][1]);
    assert.equal(restored.sent.length, 16);
    for (let i = 0; i < 16; i++) assert.deepEqual(restored.sent[i].slice(0, 3), [0, 'code', i + 1]);
    assert.deepEqual(restored.sent[15], sent[0]);
    restored.ui.pattern(16);
    restored.ui.onclick(14, 16);
    assert.deepEqual(restored.sent.pop(), expansion(16, -1, sent[0][3], 16));
});

test('two UTF-8 byte ranges highlight only the corresponding code after a wrap', () => {
    const {ui, highlighted} = instance();
    const prefix = '// é ♫ 🌙\n' + ' '.repeat(63);
    ui.report('edited', 1, prefix + 'c3 g4');
    const start = Buffer.byteLength(prefix);
    ui.report('highlight', start, start + 2, start + 4, start + 5);
    ui.paint();
    assert.deepEqual(highlighted, ['c', '3', '4']);
    highlighted.length = 0;
    ui.pattern(2);
    ui.paint();
    assert.deepEqual(highlighted, []);
});

test('Earlier and Later hold the chosen page until transport changes', () => {
    const {ui, frame} = instance();
    const page = () => frame().filter(s => /^[A-J]$/.test(s)).join('');
    ui.report('edited', 1, 'ABCDEFGHIJ'.split('').join('\n'));
    ui.report('state', 1, 0, 120);
    ui.report('highlight', 0, 1);
    assert.equal(page(), 'ABCDE');
    ui.onclick(440, 16); // Later
    ui.report('state', 1, 1, 120);
    assert.equal(page(), 'FGHIJ');
    ui.onclick(415, 16); // Earlier
    ui.report('highlight', 18, 19);
    assert.equal(page(), 'ABCDE');
    ui.report('state', 0, 1, 120);
    ui.report('state', 1, 0, 120);
    ui.report('highlight', 18, 19);
    assert.equal(page(), 'FGHIJ');
});

test('pattr recall restores the original bank without changing another device or writing back', () => {
    const a = instance(), b = instance('windows');
    a.ui.scores(0);
    assert.deepEqual(a.sent, []);
    a.ui.bang();
    const defaults = a.sent.splice(0);
    a.ui.report('edited', 1, 'first');
    b.ui.report('edited', 1, 'second');
    const saved = a.sent.at(-1)[1];
    a.sent.length = b.sent.length = 0;
    a.ui.report('highlight', 0, 1);
    a.ui.report('error', 'old error');
    a.ui.scores(0);
    assert.deepEqual(a.sent, defaults);
    assert.ok(!a.frame().includes('old error'));
    assert.deepEqual(a.highlighted, []);
    a.ui.scores(saved);
    assert.equal(a.sent.length, 32);
    assert.deepEqual(a.sent[16], [0, 'code', 1, 'first']);
    assert.deepEqual(b.sent, []);
    b.frame();
    assert.deepEqual(a.faces, new Set(['Arial', 'Menlo']));
    assert.deepEqual(b.faces, new Set(['Arial', 'Consolas']));
    b.ui.onclick(14, 16);
    assert.deepEqual(b.sent, [expansion(1, -1, 'second', 16)]);
});

test('pattern messages select the same slot as the native player and clear the old error', () => {
    const {ui, sent, frame} = instance();
    ui.report('error', 'pattern one');
    ui.pattern(3.75);
    ui.pattern(NaN);
    assert.ok(!frame().includes('pattern one'));
    ui.onclick(14, 12);
    assert.equal(sent.pop()[2], 3);
});

test('malformed recall preserves the bank and reports an error until a valid recall', () => {
    const {ui, sent, frame} = instance();
    ui.report('edited', 1, 'note("a3")');
    const saved = sent[1][1];
    sent.length = 0;
    const encoded = value => 'v1_' + encodeURIComponent(JSON.stringify(Array(16).fill(value)));
    for (const bad of ['v1_%', 'v1_[]', 'v2_unsupported', encoded(3), encoded('a\0b')]) {
        ui.scores(bad);
        ui.report('state', 1, 0, 120);
        assert.ok(frame().includes('Could not read saved code'));
        assert.deepEqual(sent, []);
        ui.bang();
        assert.deepEqual(sent[0], [0, 'code', 1, 'note("a3")']);
        sent.length = 0;
        ui.scores(saved);
        assert.ok(!frame().includes('Could not read saved code'));
        sent.length = 0;
    }
});

test('preview paints the reported action and cannot change playback or automation while Live runs', () => {
    const {ui, sent, changes, frame} = instance();
    let label, opacity, redraws = 0;
    const button = {
        max: ui.max,
        mgraphics: {
            ...ui.mgraphics,
            redraw() { redraws++; },
            text_measure: text => [text.length * 6, 11],
            show_text(text) { label = text; opacity = this.color[3]; }
        },
        outlet(index, message) {
            assert.deepEqual([index, message], [0, 'bang']);
            ui.report('toggle');
        }
    };
    runInNewContext(preview, button, {filename: 'rustel.preview.js'});
    function state(playing, host, audition, tail, expected) {
        const report = ['state', playing, 0, 120, host, audition, tail, 0];
        ui.report(...report);
        button.report(...report);
        button.paint();
        assert.equal(label, expected);
        assert.equal(opacity < 1, !!host);
    }
    state(0, 0, 0, 0, 'Play');
    button.onclick();
    assert.deepEqual(sent.pop(), [0, 'preview', 1]);
    state(1, 0, 1, 0, 'Stop');
    assert.equal(redraws, 1);
    button.report('meters', 1, 0);
    state(1, 0, 1, 0, 'Stop');
    assert.equal(redraws, 1);
    button.onclick();
    assert.deepEqual(sent.pop(), [0, 'preview', 0]);
    state(0, 0, 0, 1, 'Cut');
    ui.report('toggle');
    assert.deepEqual(sent.pop(), [0, 'preview', 0]);
    state(0, 0, 0, 0, 'Play');
    state(1, 0, 1, 0, 'Stop');
    for (const playing of [1, 0]) {
        state(playing, 1, 0, 0, 'Play');
        assert.equal(frame().includes('Play off'), !playing);
        button.onclick();
        ui.report('toggle'); // Also ignore the editor shortcut.
        assert.deepEqual(sent, []);
        assert.deepEqual(changes, []);
    }
    state(0, 0, 0, 0, 'Play');
    button.onclick();
    assert.deepEqual(sent, [[0, 'preview', 1]]);
});

function expansion(slot, offset, source, y = -1) {
    return [0, 'expand', slot, offset, 0, 0, 0, 1, .5, 0, .2, .7, .9, y, source];
}

test('clicks expand the score at a UTF-16 offset across wraps, blank lines and Unicode', () => {
    const {ui, sent} = instance();
    const source = 'x'.repeat(59) + '🌙é中\n\nabc';
    ui.report('edited', 1, source);
    sent.length = 0;
    for (const [x, y, offset] of [[506, 40, 59], [42, 55, 62], [70, 74, 64], [400, 90, source.length], [12, 16, -1]]) {
        ui.onclick(x, y);
        assert.deepEqual(sent.pop(), expansion(1, offset, source, y));
    }
    ui.pattern(16);
    ui.onclick(45, 40);
    assert.deepEqual(sent, [expansion(16, 0, '', 40)]);
});

test('expanded editor can choose a slot and commit to it after automation moves away', () => {
    const {ui, sent, changes} = instance();
    for (const slot of [0, 1.5, 17]) {
        ui.report('choose', slot);
        ui.report('edited', slot, 'invalid');
    }
    ui.report('choose', 14);
    assert.deepEqual(changes, [['pattern', 'int', 14]]);
    assert.deepEqual(sent, [expansion(14, -1, '')]);
    ui.pattern(3);
    ui.report('edited', 3, 'a separate pattern');
    ui.pattern(5);
    ui.report('edited', 14, 'a\rb');
    assert.deepEqual(sent.at(-2), [0, 'code', 14, 'a\nb']);
    ui.report('edited', 14); // Max can omit an empty trailing symbol.
    assert.deepEqual(sent.at(-2), [0, 'code', 14, '']);
    const restored = instance();
    restored.ui.scores(sent.at(-1)[1]);
    assert.deepEqual(restored.sent[13], [0, 'code', 14, '']);
    assert.deepEqual(restored.sent[2], [0, 'code', 3, 'a separate pattern']);
    ui.onclick(14, 16);
    assert.deepEqual(sent.at(-1), expansion(5, -1, '', 16));
});

test('wheel and thumb retain the manual viewport while events advance', () => {
    const {ui, sent, frame} = instance();
    const page = () => frame().filter(s => /^[A-O]$/.test(s)).join('');
    const source = 'ABCDEFGHIJKLMNO'.split('').join('\n');
    ui.report('edited', 1, source);
    sent.length = 0;
    ui.report('state', 1, 0, 120, 1, 0, 0);
    ui.report('highlight', 0, 1);
    ui.onwheel(80, 70, 0, -.5);
    assert.equal(page(), 'ABCDE');
    ui.onwheel(80, 70, 0, -.5);
    assert.equal(page(), 'BCDEF');
    ui.report('state', 1, 1, 120, 1, 0, 0);
    ui.report('highlight', 28, 29);
    assert.equal(page(), 'BCDEF');
    ui.onwheel(80, 70, 0, 1);
    assert.equal(page(), 'ABCDE');
    ui.onclick(522, 115);
    assert.equal(page(), 'KLMNO');
    ui.ondrag(522, 32, 1);
    assert.equal(page(), 'ABCDE');
    ui.ondrag(522, 32, 0);
    ui.ondrag(522, 115, 1);
    assert.equal(page(), 'ABCDE');
    ui.onclick(522, 34);
    ui.ondrag(522, 115, 1);
    ui.ondrag(522, 115, 0);
    assert.equal(page(), 'KLMNO');
    ui.onclick(35, 40);
    assert.deepEqual(sent, [expansion(1, 20, source, 40)]);
});

test('the arrow, skull and full rustel mark toggle the editor in both states', () => {
    const {ui, sent, frame, pixels} = instance();
    const source = 'x'.repeat(80) + '\nnext';
    ui.report('edited', 1, source);
    for (const open of [0, 1]) {
        ui.report('state', 0, 0, 120, 0, 0, 0, open);
        const labels = frame();
        assert.ok(!labels.includes('Editor'));
        assert.ok(!labels.includes('Edit Inline'));
        assert.ok(labels.includes('P01'));
        assert.ok(labels.indexOf('P01') < labels.indexOf('120.0 BPM'));
        assert.deepEqual(labels.filter(t => /^\d+$/.test(t)).slice(0, 2), ['1', '2']);
        assert.ok(pixels.some(([x]) => x === 108)); // Last column of the L.
        for (const x of [14, 38, 57, 72, 92, 108]) {
            ui.onclick(x, 12);
            assert.deepEqual(sent.pop(), open ? [0, 'collapse'] : expansion(1, -1, source, 12));
        }
        ui.onclick(490, 16);
        assert.equal(sent.length, 2);
    }
    ui.pattern(16);
    assert.ok(frame().includes('P16'));
});
