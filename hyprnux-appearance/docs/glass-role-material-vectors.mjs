#!/usr/bin/env node
// Writes docs/glass-role-material-vectors.json: what hyprnux-shell's glass generator gives
// each role for a slot's unedited built-in Hyprnux look (its roleMaterial, the branch
// that takes the preset model's role material), checked by glass::looks'
// `role_material_vectors_match_the_shell` test against `default_role_material`.
//
// The values come from the shell's own modules, unchanged: roleMaterial is not exported, so a
// load hook appends one export line to the generator module's source in memory (the file is never
// written). Whether that branch was taken is seen from outside: it is the only one that reads the
// preset model's materials, so the same call with those materials emptied gives another result
// exactly when it was taken. Run from the root of this repository after a change to the shell's
// glass or to builtins.json/looks.json, with, as the argument, a folder that holds the shell's
// sources at packages/hyprnux-shell/:
//
//   node hyprnux-appearance/docs/glass-role-material-vectors.mjs <folder> \
//       > hyprnux-appearance/docs/glass-role-material-vectors.json
import fs from "node:fs";
import path from "node:path";
import { registerHooks } from "node:module";
import { pathToFileURL } from "node:url";

// The shell is read from the folder given, never found from this file's place. A dev generator;
// no package build runs it.
if (process.argv.length !== 3) {
    console.error("usage: node glass-role-material-vectors.mjs <folder holding packages/hyprnux-shell>");
    process.exit(2);
}
const REPO = pathToFileURL(path.resolve(process.argv[2]) + path.sep);
const GLASS = new URL("packages/hyprnux-shell/services/glass/", REPO);
const CONFIG = new URL("packages/hyprnux-shell/config/", REPO);

registerHooks({
    load(url, context, nextLoad) {
        const result = nextLoad(url, context);
        if (url === new URL("GlassLua.mjs", GLASS).href) {
            result.source = String(result.source) + "\nexport { roleMaterial as __roleMaterial };\n";
        }
        return result;
    },
});

const { __roleMaterial: roleMaterial } = await import(new URL("GlassLua.mjs", GLASS));
const { bundleBuiltins, loadLooksModel, lookMaterials } = await import(new URL("GlassLooks.mjs", GLASS));
const { loadBuiltins, ROLES, COLOR_FIELDS } = await import(new URL("GlassResolve.mjs", GLASS));

const json = name => JSON.parse(fs.readFileSync(new URL(name, CONFIG), "utf8"));
const bundle = bundleBuiltins(json("glass-builtins.json"), json("glass-looks.json"));
const builtins = loadBuiltins(bundle);
const withoutMaterials = { materials: {}, presets: builtins.presets };

const LOOK_NAMES = ["hyprnux-apps", "hyprnux-shell", "hyprnux-small", "frosted"];

// `glass` sections: each is an appearance.json "glass" section, as the shell reads it.
const SECTIONS = [
    ["empty section", {}],
    ["no section", null],
    ["default style set elsewhere", { default: "frosted", slots: { shell: "clear" } }],
    ["a new label only", { looks: { "hyprnux-apps": { label: "Mine", description: "Still the default" } } }],
    ["hyprglass 0.11 fields only", {
        looks: {
            "hyprnux-apps": { focus_light: 0.5, frost: 0.3, dark: { focus_light_color: "#FF000080" } },
            "hyprnux-shell": { edge_height: 12, fresnel_reflection: 0.4, light: { edge_thickness_px: 1.5 } },
            "hyprnux-small": { edge_thickness_px: 2, light: { frost_blur: 4 } },
        },
    }],
    ["a field edited", { looks: { "hyprnux-apps": { blur_strength: 3.0, frost: 0.2 } } }],
    ["inherits edited", { looks: { "hyprnux-shell": { inherits: "frosted" } } }],
    ["a dark part edited", { looks: { "hyprnux-small": { dark: { tint_color: "#11223344" } } } }],
    ["null tombstones", { looks: { "hyprnux-apps": null, "hyprnux-shell": { blur_strength: null, frost: 0.25 } } }],
    ["a field that does not parse", { looks: { "hyprnux-small": { blur_strength: "strong" } } }],
    ["preset model, built-in preset", { preset: "frosted" }],
    ["preset model, built-in material overridden", { preset: "hyprnux", materials: { ui: { blur_strength: 5.0 } } }],
    // A user preset whose roles.notification names another material: the built-in `hyprnux` one overridden and a
    // new one on top of it. The default look's notification keeps the shipped preset model's material.
    ["preset model, a user preset changes roles.notification", {
        preset: "mine",
        presets: {
            hyprnux: { roles: { notification: "ui-notification-clear" } },
            mine: { inherits: "hyprnux", roles: { notification: "ui-notification-frosted" } },
        },
    }],
];

// One part (shared, dark or light) in appearance.json's own shape: colors as "#RRGGBBAA".
function part(fields) {
    const out = {};
    for (const key of Object.keys(fields).sort()) {
        const value = fields[key];
        out[key] = COLOR_FIELDS.has(key) ? "#" + (value >>> 0).toString(16).toUpperCase().padStart(8, "0") : value;
    }
    return out;
}

const lines = [];
for (const [name, glass] of SECTIONS) {
    const model = loadLooksModel(bundle, glass);
    const materials = lookMaterials(model.looks);
    for (const role of ROLES) {
        for (const look of LOOK_NAMES) {
            const flat = roleMaterial(model, materials, builtins, look, role);
            const probe = roleMaterial(model, materials, withoutMaterials, look, role);
            const taken = JSON.stringify(flat) !== JSON.stringify(probe);
            const expected = taken ? { shared: part(flat.shared), dark: part(flat.dark), light: part(flat.light) } : null;
            lines.push(JSON.stringify({ name, glass, look, role, expected }));
        }
    }
}

process.stdout.write(JSON.stringify({
    _comment: "What hyprnux-shell's glass generator gives a role for a slot's unedited built-in "
        + "Hyprnux look: the preset model's material for that role, flattened and not filled, with the look's hyprglass 0.11 "
        + "fields laid over it. Written by docs/glass-role-material-vectors.mjs from the shell's own modules; checked by "
        + "glass::looks' role_material_vectors_match_the_shell.",
    _shape: "Each vector's `glass` is an appearance.json \"glass\" section, `look` the look name the role resolved to, `role` "
        + "one of the seven roles. `expected` is null when that branch does not apply (another look, an edited one, the "
        + "menu or the veil); otherwise its `shared`, `dark` and `light` parts hold exactly the fields set, colors as "
        + "\"#RRGGBBAA\", numbers as JavaScript has them.",
}, null, 2).replace(/\n}$/, ",\n  \"vectors\": [\n") + lines.map(line => "    " + line).join(",\n") + "\n  ]\n}\n");
