// Build a Max for Live instrument with a readable, editable patching view.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const output = resolve(process.argv[2] || fileURLToPath(new URL('../../target/ableton-live', import.meta.url)));
const platform = process.argv[3] ?? (process.platform === 'win32' ? 'windows-x64' : 'macos-arm64');
// External file types follow https://docs.cycling74.com/userguide/filetypes/
const players = {
    'macos-arm64': {name:'rustel.player~.mxo', type:'iLaX'},
    'windows-x64': {name:'rustel.player~.mxe64', type:'mx64'}
};
if (!Object.hasOwn(players, platform)) throw Error('Unsupported Max device platform ' + platform);

const boxes = [], lines = [], parameters = {};
function box(id, maxclass, rect, outlets, attrs = {}, presentation) {
    const b = { id, maxclass, numinlets: 1, numoutlets: outlets.length,
        outlettype: outlets, patching_rect: rect, ...attrs };
    if (presentation) Object.assign(b, { presentation: 1, presentation_rect: presentation });
    boxes.push({box: b});
    return id;
}
function obj(id, text, x, y, outlets = [''], attrs = {}) {
    return box(id, 'newobj', [x, y, Math.max(70, text.length * 6 + 15), 22], outlets, {text, ...attrs});
}
function wire(source, target, outlet = 0, inlet = 0) {
    lines.push({patchline: {source: [source, outlet], destination: [target, inlet]}});
}
function param(id, name, kind, rect, initial, options, attrs = {}) {
    const valueof = {parameter_longname:name, parameter_shortname:name, parameter_initial:[initial],
        parameter_initial_enable:1, parameter_type:0, ...options};
    parameters[id] = [name, name, 0];
    return box(id, kind, [rect[0],rect[1]+420,rect[2],rect[3]], ['', 'float'], {
        varname:id, parameter_enable:1, saved_attribute_attributes:{valueof}, ...attrs
    }, rect);
}
function input(source, name, x, y, outlet = 0) {
    const prefix = obj('to-'+name, 'prepend '+name, x, y);
    wire(source, prefix, outlet);
    wire(prefix, 'player');
}
function label(id, text, rect, attrs = {}) {
    return box(id,'live.comment',[rect[0],rect[1]+420,rect[2],rect[3]],[],{text, ...attrs},rect);
}

// One main stereo pair and 16 independent taps. Route can also put any
// individual orbit (including 15) on the main output.
const signals = Array(34).fill('signal');
obj('player','rustel.player~ 16',264,242,[...signals,'','int'],{patching_rect:[264,242,464,22]});
obj('phase','plugphasor~',397,36,['signal','list']);
wire('phase','player');
obj('clock','plugsync~',24,36,['int','int','int','float','list','float','float','int','int']);
input('clock','running',24,92);
input('clock','tempo',144,92,5);
input('clock','beat',264,92,6);
obj('notes','midiin',540,36,['int']);
input('notes','midi',540,92);
obj('out','plugout~ @chans 34',264,342,signals,{numinlets:signals.length,patching_rect:[264,342,436,22]});
signals.forEach((_,i)=>wire('player','out',i,i));
obj('noteout','midiout',750,342,[]);
wire('player','noteout',signals.length+1);
obj('ready','live.thisdevice',705,36,['bang','int','int']);
obj('init','t 1 b b b',705,77,['int','bang','bang','bang']);
wire('ready','init');
// Observe this Set's arrangement loop once the Live API is ready. The
// right inlet selects the song, and the left outlet emits initial values
// and subsequent changes. Positions and lengths are in quarter notes.
obj('song','live.path live_set',824,77,['','','']);
wire('init','song',3);
['loop','loop_start','loop_length'].forEach((property,i)=>{
    const y = 120 + 70*i;
    const observer = obj('observe-'+property,'live.observer '+property,824,y,['',''],{numinlets:2});
    wire('song',observer,0,1);
    input(observer,property === 'loop' ? 'loop_enabled' : property,824,y+30);
});
// The editor belongs to this device. Hide it when the user changes
// tracks. Defer the edit flush until the Live API notification returns.
obj('track','live.path live_set view selected_track',760,458,['','','']);
wire('init','track',3);
obj('defer','deferlow',760,498);
wire('track','defer',1);
box('hide','message',[760,538,67,22],[''],{text:'collapse',numinlets:2});
wire('defer','hide');
wire('hide','player');
obj('updates','qmetro 50',705,123,['bang'],{numinlets:2});
wire('init','updates');
box('poll','message',[705,171,43,22],[''],{text:'poll',numinlets:2});
wire('updates','poll');
wire('poll','player');

const width = 666;
const toggle = {parameter_type:2,parameter_enum:['Off','On'],parameter_mmax:1};
const playRect = [544,39,54,19];
const transport = {annotation:'Play or stop rustel. With Live stopped, preview starts at beat one.',text:'Play',texton:'Stop',mode:1};
param('play','Play','live.text',playRect,1,toggle,{...transport,hidden:1});
param('output','Output','live.dial',[602,69,58,58],-6,{parameter_unitstyle:4,parameter_mmin:-60,parameter_mmax:6});
param('tail','Tail','live.dial',[542,69,58,58],100,{parameter_unitstyle:2,parameter_mmin:0,parameter_mmax:8001,parameter_exponent:2});
param('sync','Sync','live.text',[604,39,54,19],1,toggle,{text:'Sync',texton:'Sync',mode:1});
label('slot','Pattern',[542,10,58,19],{fontsize:11.0});
param('pattern','Pattern','live.numbox',[604,10,54,19],1,{parameter_type:1,parameter_unitstyle:0,parameter_mmin:1,parameter_mmax:16});
const routes = ['Mix',...Array.from({length:16},(_,i)=>'Orbit '+i)];
param('route','Route','live.menu',[544,139,114,18],0,{parameter_type:2,parameter_enum:routes,parameter_mmax:16},
    {numoutlets:3,outlettype:['','','float']});
['play','output','tail','sync','pattern','route'].forEach((id,i)=>input(id,id,18+115*i,180));

// Audition while stopped without writing to the Play automation lane.
box('preview','live.text',[544,625,54,19],['int',''],{
    ...transport,varname:'preview',parameter_enable:0
},playRect);
// The engine owns audition state, including keyboard and panel actions.
// A click requests one toggle regardless of the button's cached value.
box('audition','message',[705,210,94,22],[''],{text:'report toggle',numinlets:2});
wire('preview','audition');
wire('audition','display');

// The text editor is in front of the highlighted score only while editing.
// The pattr blob is per instance and belongs to the Set.
box('editor','textedit',[22,650,526,88],['','int','',''],{
    varname:'editor', hidden:1, outputmode:1, nosymquotes:1, keymode:0, tabmode:1,
    bangmode:0, fontname:'Menlo', fontsize:13.0, border:1, parameter_enable:0,
    saved_attribute_attributes:{bgcolor:{expression:'themecolor.live_lcd_bg'},
        textcolor:{expression:'themecolor.live_lcd_control_fg_alt'}}
},[9,36,526,88]);
box('display','v8ui',[22,424,532,156],['',''],{
    filename:'rustel.score.js', textfile:{filename:'rustel.score.js',flags:0,embed:0,autowatch:1},
    varname:'display',parameter_enable:0,border:0,
    annotation:'Click a note to edit it. Drag the top edge to resize. Scroll longer patterns with the wheel. Press Esc to close.'
},[6,6,532,156]);
obj('scores','pattr scores @thru 2',640,645,['','',''],{
    varname:'scores',restore:[0],saved_object_attributes:{parameter_enable:1},
    saved_attribute_attributes:{valueof:{parameter_type:3,parameter_invisible:1,
        parameter_initial_enable:0,parameter_longname:'Scores',parameter_shortname:'Scores'}}
});
parameters.scores = ['Scores','Scores',0];
obj('read','prepend scores',640,700);
obj('report','prepend report',762,400);
wire('init','scores',2);
wire('init','display',1);
wire('to-pattern','display');
wire('player','report',signals.length);
wire('report','display');
wire('editor','display');
wire('display','player');
wire('display','scores',1);
wire('scores','read');
wire('read','display');

const patcher = {
    fileversion:1, appversion:{major:9,minor:1,revision:5,architecture:'x64',modernui:1},
    classnamespace:'box', rect:[60,60,1030,780], openrect:[0,0,width,169],
    openinpresentation:1, devicewidth:width, default_fontsize:11.0, default_fontname:'Arial',
    title:'rustel', description:'A pattern instrument synchronized to Live.', tags:'instrument',
    boxes, lines, parameters, dependency_cache:[players[platform],{name:'rustel.score.js',type:'TEXT',implicit:1}],
    latency:0, project:{version:1, autoorganize:1, hideprojectwindow:1, showdependencies:1,
        autolocalize:0, contents:{patchers:{}}, layout:{}, searchpath:{}, amxdtype:1768515945,
        readonly:0, devpathtype:0,devpath:'.'}, autosave:0
};
const patch = Buffer.from(JSON.stringify({patcher},null,2)+'\n\0');
const header = Buffer.alloc(32);
header.write('ampf'); header.writeUInt32LE(4,4); header.write('iiiimeta',8);
header.writeUInt32LE(4,16); header.write('ptch',24); header.writeUInt32LE(patch.length,28);
mkdirSync(output,{recursive:true});
writeFileSync(resolve(output,'rustel.amxd'),Buffer.concat([header,patch]));

// Use the exact artwork and the synchronously prepared sound from the engine.
const read = path => readFileSync(new URL(path,import.meta.url),'utf8');
const logo = [...read('../../src/editor/logo.rs').matchAll(/b"([.BS#]{80})"/g)].map(m=>m[1]);
const first = read('../external/live.rs').match(/const FIRST: &str = r#"(.*)"#;/)?.[1];
if (logo.length !== 18 || !first) throw Error('Check the engine artwork and starter pattern');
const ui = read('display.js').replace('/* LOGO */ null', JSON.stringify(logo))
    .replace('/* FIRST */ null', JSON.stringify(first));
writeFileSync(resolve(output,'rustel.score.js'),ui);
