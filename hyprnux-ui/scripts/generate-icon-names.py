#!/usr/bin/env python3
"""
Generate the Rust IconName table from the Phosphor icons catalog: the enum,
each icon's codepoint, kebab-case name and search keywords, and the list of
every icon.

The catalog is `@phosphor-icons/core`'s `icons` export, dumped to JSON
(the version must match the bundled `src/icons/phosphor/Phosphor.ttf`):

    npm pack @phosphor-icons/core@2.1.1 && tar -xzf phosphor-icons-core-2.1.1.tgz
    node --input-type=module -e "import { icons } from './package/dist/index.mjs'; \
        process.stdout.write(JSON.stringify(icons))" > phosphor-icons.json

Usage:
    python3 scripts/generate-icon-names.py --input phosphor-icons.json --output src/icons/generated.rs
"""

import json
import sys
import argparse


def parse_catalog(content: str) -> list[dict]:
    """Each icon's pascal_name, name, codepoint and keywords (its tags then
    its categories, without Phosphor's `*new*`-style markers)."""
    icons = []
    for icon in json.loads(content):
        keywords = []
        for word in list(icon.get("tags", [])) + list(icon.get("categories", [])):
            if word.startswith("*") or word in keywords:
                continue
            keywords.append(word)
        icons.append({
            "pascal_name": icon["pascal_name"],
            "name": icon["name"],
            "codepoint": int(icon["codepoint"]),
            "keywords": keywords,
        })
    return icons


def rust_str(value: str) -> str:
    """A Rust string literal for `value`: UTF-8 kept as is, `\\` and `"`
    escaped (catalog words hold no other character Rust would refuse)."""
    if any(ord(c) < 0x20 for c in value):
        raise ValueError(f"control character in catalog word {value!r}")
    return '"' + value.replace("\\", "\\\\").replace('"', '\\"') + '"'


def generate_rust(icons: list[dict]) -> str:
    """Generate the Rust source file with IconName enum and codepoint mapping."""
    lines = []
    lines.append("// Auto-generated from the @phosphor-icons/core catalog.")
    lines.append("// Re-run `python3 scripts/generate-icon-names.py` to update.")
    lines.append("//")
    lines.append(f"// Total icons: {len(icons)}")
    lines.append("")
    lines.append("#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]")
    lines.append("#[allow(missing_docs)]")
    lines.append("pub enum IconName {")
    for icon in icons:
        lines.append(f"    {icon['pascal_name']},")
    lines.append("}")
    lines.append("")
    # Kept exactly as written here, so a regenerated file equals the committed one.
    lines.append("#[rustfmt::skip]")
    lines.append("impl IconName {")
    lines.append("    /// Unicode codepoint in the Phosphor font (Private Use Area).")
    lines.append("    pub fn codepoint(&self) -> char {")
    lines.append("        // All codepoints are valid Unicode PUA characters")
    lines.append("        let cp = match self {")
    for icon in icons:
        lines.append(f"            Self::{icon['pascal_name']} => 0x{icon['codepoint']:04X},")
    lines.append("        };")
    lines.append("        // Safety: all Phosphor codepoints are valid Unicode (PUA range)")
    lines.append("        unsafe { char::from_u32_unchecked(cp) }")
    lines.append("    }")
    lines.append("")
    lines.append("    /// Every icon, in the catalog's order.")
    lines.append(f"    pub const ALL: [IconName; {len(icons)}] = [")
    for icon in icons:
        lines.append(f"        Self::{icon['pascal_name']},")
    lines.append("    ];")
    lines.append("")
    lines.append("    /// Phosphor's own kebab-case name (`\"address-book\"`): the name settings")
    lines.append("    /// manifests and the shell use for this icon.")
    lines.append("    pub fn name(&self) -> &'static str {")
    lines.append("        match self {")
    for icon in icons:
        lines.append(f"            Self::{icon['pascal_name']} => {rust_str(icon['name'])},")
    lines.append("        }")
    lines.append("    }")
    lines.append("")
    lines.append("    /// The icon a Phosphor kebab-case name stands for ([`Self::name`]).")
    lines.append("    pub fn from_name(name: &str) -> Option<IconName> {")
    lines.append("        Some(match name {")
    for icon in icons:
        lines.append(f"            {rust_str(icon['name'])} => Self::{icon['pascal_name']},")
    lines.append("            _ => return None,")
    lines.append("        })")
    lines.append("    }")
    lines.append("")
    lines.append("    /// Phosphor's search keywords for this icon: its tags, then its categories.")
    lines.append("    pub fn keywords(&self) -> &'static [&'static str] {")
    lines.append("        match self {")
    for icon in icons:
        words = ", ".join(rust_str(word) for word in icon["keywords"])
        lines.append(f"            Self::{icon['pascal_name']} => &[{words}],")
    lines.append("        }")
    lines.append("    }")
    lines.append("}")
    lines.append("")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description="Generate Rust IconName enum from Phosphor catalog")
    parser.add_argument("--input", "-i", default=None, help="Path to phosphor icons.ts (default: stdin)")
    parser.add_argument("--output", "-o", default=None, help="Path to output .rs file (default: stdout)")
    args = parser.parse_args()

    if args.input:
        with open(args.input, "r") as f:
            content = f.read()
    else:
        content = sys.stdin.read()

    icons = parse_catalog(content)
    if not icons:
        print("ERROR: No icons found in input", file=sys.stderr)
        sys.exit(1)

    print(f"Parsed {len(icons)} icons", file=sys.stderr)

    rust_source = generate_rust(icons)

    if args.output:
        with open(args.output, "w") as f:
            f.write(rust_source)
        print(f"Written to {args.output}", file=sys.stderr)
    else:
        print(rust_source)


if __name__ == "__main__":
    main()
