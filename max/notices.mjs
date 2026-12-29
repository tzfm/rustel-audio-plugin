// Match the dependency notices in release.yml, plus the Max SDK.
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

if (!process.argv[2]) throw Error('Usage: node max/notices.mjs <output-directory>');
const output = resolve(process.argv[2]);
const root = fileURLToPath(new URL('../', import.meta.url));
const options = { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 };
const host = execFileSync('rustc', ['--print', 'host-tuple'], options).trim();
const { packages } = JSON.parse(execFileSync('cargo', [
    'metadata', '--locked', '--format-version', '1', '--filter-platform', host
], options));

const notices = [readFileSync(join(root, 'LICENSE'), 'utf8')];
function append(crate, path, label = basename(path)) {
    const text = readFileSync(path, 'utf8');
    if (!text.trim()) throw Error(`Empty notice for ${crate} at ${path}`);
    notices.push(`--- ${crate} / ${label} ---\n\n${text}`);
}

function collect(crate, pattern, folder = '.') {
    const pkg = packages.find(p => p.name === crate);
    if (!pkg) throw Error(`Missing package ${crate}`);
    const dir = join(dirname(pkg.manifest_path), folder);
    const files = typeof pattern === 'string' ? [pattern] :
        readdirSync(dir).filter(name => pattern.test(name)).sort((a, b) => a.localeCompare(b, 'en'));
    if (!files.length) throw Error(`Missing notices for ${crate} in ${dir}`);
    for (const file of files) append(crate, join(dir, file));
}

collect('rustel-engine', '../../NOTICE.md');
collect('rustel-engine', '../../LICENSE');
collect('rustel-hydra', /^LICENSE/);
collect('rustel-hydra', 'NOTICE.md');
collect('rustel-core', /^LICENSE-/);
collect('rustel-jsruntime', /^LICENSE-/);
append('nice-plug', join(root, 'licenses/nice-plug.txt'), 'LICENSE');
collect('epaint_default_fonts', /\.txt$/, 'fonts');
collect('baseview', 'LICENSE-MIT');
collect('egui-baseview', 'LICENSE-MIT');
if (process.platform !== 'linux') collect('fragile', 'LICENSE');
collect('rfd', 'LICENSE');
collect('clap-sys', /^LICENSE-/);
collect('vst3', /^LICENSE-/);
append('max-sdk-base', join(root, 'target/max-sdk-base/LICENSE.md'));

mkdirSync(output, { recursive: true });
writeFileSync(join(output, 'LICENSE.txt'), notices.join('\n\n'));
