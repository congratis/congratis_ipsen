import { createHash } from "node:crypto";
import { readdir, readFile, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const distDir = join(dirname(fileURLToPath(import.meta.url)), "..", "dist");

async function filesIn(relativeDir) {
    const entries = await readdir(join(distDir, relativeDir), { withFileTypes: true });
    const nested = await Promise.all(entries.map(entry => {
        const relative = join(relativeDir, entry.name);
        return entry.isDirectory() ? filesIn(relative) : [relative];
    }));
    return nested.flat();
}

// Плагин 3.x выкладывает рядом с `index.js` ES-чанки и `.wasm` в `assets/`, поэтому версия
// считается по всему содержимому `js/` (кроме source map), а не только по точке входа.
async function fingerprintDir(relativeDir) {
    const files = (await filesIn(relativeDir)).filter(file => !file.endsWith(".map")).sort();
    if (!files.includes(join(relativeDir, "index.js"))) {
        throw new Error(`${relativeDir}/index.js not found: run \`npm run build\` first`);
    }
    const hash = createHash("sha256");
    for (const file of files) {
        hash.update(file);
        hash.update(await readFile(join(distDir, file)));
    }
    return hash.digest("hex").slice(0, 16);
}

const jsVersion = await fingerprintDir("js");

const htmlPath = join(distDir, "index.html");
let html = await readFile(htmlPath, "utf8");

for (const [placeholder, version] of [
    ["__JS_VERSION__", jsVersion],
]) {
    if (!html.includes(placeholder)) {
        throw new Error(`Missing asset version placeholder: ${placeholder}`);
    }
    html = html.replaceAll(placeholder, version);
}

if (html.includes("__JS_VERSION__")) {
    throw new Error("An asset version placeholder was not replaced");
}

await writeFile(htmlPath, html);
console.log(`Finalized frontend asset URLs (js=${jsVersion})`);
