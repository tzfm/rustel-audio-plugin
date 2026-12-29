// node --test max/device/test.mjs
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtempSync, readFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {test} from 'node:test';
import {fileURLToPath} from 'node:url';
import {runInNewContext} from 'node:vm';

function build() {
    const dir = mkdtempSync(join(tmpdir(), 'rustel device '));
    try {
        const script = fileURLToPath(new URL('build.mjs', import.meta.url));
        execFileSync(process.execPath, [script, dir], {cwd: dir});
        return {
            device: readFileSync(join(dir, 'rustel.amxd')),
            display: readFileSync(join(dir, 'rustel.js'), 'utf8')
        };
    } finally {
        rmSync(dir, {recursive: true, force: true});
    }
}
const {device, display} = build();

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
    assert.equal(boxes.get('player').text, 'rustel.audio~ 16');
    assert.equal(boxes.get('out').text, 'plugout~ @chans 34');
    for (let i = 0; i < 34; i++) {
        assert.equal(boxes.get('player').outlettype[i], 'signal');
        check(`player:${i}>out:${i}`);
    }
    check('phase:0>player:0');
    check('player:34>report:0');
    check('player:35>noteout:0');
    const controls = ['pattern', 'play', 'tail', 'output', 'sync', 'route'];
    const sources = {running: 'clock:0', tempo: 'clock:5', beat: 'clock:6', midi: 'notes:0'};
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
    check('scores:0>read:0');
    check('read:0>display:0');
    const scores = boxes.get('scores');
    assert.equal(scores.saved_object_attributes.parameter_enable, 1);
    assert.equal(scores.saved_attribute_attributes.valueof.parameter_type, 3);
    assert.equal(scores.saved_attribute_attributes.valueof.parameter_invisible, 1);
});

// Model only the Max messages crossing the display boundary.
function instance() {
    const sent = [], highlighted = [], labels = [];
    const editor = {
        hidden: 1,
        message(name, value) {
            if (name === 'set') this.draft = value;
            if (name === 'bang') ui.text(this.draft);
        }
    };
    const ui = {
        patcher: {getnamed: name => name === 'editor' && editor},
        outlet: (...args) => sent.push(args),
        max: {getcolor: name => name === 'live_lcd_bg' ? [0, 0, 0, 1] : [1, 1, 0, 1]},
        mgraphics: {
            init() {}, redraw() {}, rectangle() {}, fill() {}, select_font_face() {},
            set_font_size() {}, move_to() {},
            set_source_rgba(color) { this.color = color; },
            show_text(text) {
                labels.push(text);
                if (this.color[0] === 0) highlighted.push(text);
            }
        }
    };
    runInNewContext(display, ui, {filename: 'rustel.js'});
    function frame() {
        labels.length = 0;
        ui.paint();
        return labels;
    }
    return {ui, sent, editor, highlighted, frame};
}

test('Cancel discards edits and automation cannot move a draft to another slot', () => {
    const {ui, sent, editor} = instance();
    ui.onclick(495, 16);
    assert.equal(editor.hidden, 0);
    assert.ok(editor.draft.length);
    editor.draft = 'discard';
    ui.onclick(432, 16);
    ui.text('stale');
    assert.equal(editor.hidden, 1);
    assert.deepEqual(sent, []);
    ui.pattern(16);
    ui.onclick(50, 45);
    editor.draft = 'note("a2 b2")\r\n  .gain(.2) // é, 🌙';
    ui.pattern(2);
    ui.onclick(495, 16);
    assert.deepEqual(sent[0], [0, 'code', 16, editor.draft.replace('\r\n', '\n')]);
    assert.equal(sent[1][0], 1);
    const restored = instance();
    restored.ui.scores(sent[1][1]);
    assert.equal(restored.sent.length, 16);
    for (let i = 0; i < 16; i++) assert.deepEqual(restored.sent[i].slice(0, 3), [0, 'code', i + 1]);
    assert.deepEqual(restored.sent[15], sent[0]);
    restored.ui.pattern(16);
    restored.ui.onclick(495, 16);
    assert.equal(restored.editor.draft, sent[0][3]);
});

test('two UTF-8 byte ranges highlight only the corresponding code after a wrap', () => {
    const {ui, highlighted} = instance();
    const prefix = '// é ♫ 🌙\n' + ' '.repeat(63);
    ui.onclick(50, 45);
    ui.text(prefix + 'c3 g4');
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
    ui.onclick(50, 45);
    ui.text('ABCDEFGHIJ'.split('').join('\n'));
    ui.report('state', 1, 0, 120);
    ui.report('highlight', 0, 1);
    assert.equal(page(), 'ABCDE');
    ui.onclick(430, 16); // Later
    ui.report('state', 1, 1, 120);
    assert.equal(page(), 'FGHIJ');
    ui.onclick(350, 16); // Earlier
    ui.report('highlight', 18, 19);
    assert.equal(page(), 'ABCDE');
    ui.report('state', 0, 1, 120);
    ui.report('state', 1, 0, 120);
    ui.report('highlight', 18, 19);
    assert.equal(page(), 'FGHIJ');
});

test('malformed recall preserves the bank and reports an error until a valid recall', () => {
    const {ui, sent, frame} = instance();
    ui.onclick(50, 45);
    ui.text('note("a3")');
    const saved = sent[1][1];
    sent.length = 0;
    for (const bad of ['v1_%', 'v1_[]', 'v1_' + encodeURIComponent(JSON.stringify(Array(16).fill(3)))]) {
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
