project('hyprnux-gtk-theme',
        version: '0.1.0',
        meson_version: '>= 1.3.2',
        license: ['MIT', 'LGPL-2.1-or-later'],
        default_options: ['prefix=/usr'])

# Builds the GTK themes `Hyprnux` (light) and `Hyprnux-dark`: adw-gtk3's SCSS
# (upstream/, never edited) plus our override partials (src/). See README.md.

sass = find_program('sass')
python = find_program('python3')

datadir = get_option('datadir')
theme_names = ['Hyprnux', 'Hyprnux-dark']
themes = {}
# Generated files are installed under two themes, and meson cannot install one target
# twice or under another name, so each theme dir copies them (see meson/<theme>/).
copy = [python, '-c', 'import shutil, sys; shutil.copyfile(sys.argv[1], sys.argv[2])']
foreach name : theme_names
  themes += {name: datadir / 'themes' / name}
endforeach

# GTK3 sees three load paths: upstream's partials, ours, and the build dir where the
# generated `_tokens.scss` lives.
scss_args = [
  '--no-source-map',
  '--load-path=' + meson.project_source_root() / 'upstream/sass',
  '--load-path=' + meson.project_source_root() / 'src/gtk3',
  '--load-path=' + meson.project_build_root(),
]

scss_sources = run_command(
  'find', 'upstream/sass', 'src/gtk3', '-name', '*.scss',
  check: true,
).stdout().split()

defaults_json = files('values/defaults.json')
gen_defaults = files('tools/gen-defaults.py')

# Built-in defaults generated from values/defaults.json.
tokens = custom_target('tokens',
  input: defaults_json,
  output: '_tokens.scss',
  command: [python, gen_defaults, '--values', '@INPUT@', '--scss', '@OUTPUT@'],
  depend_files: ['tools/hxvalues.py', 'tools/gen-defaults.py'],
)
gtk4_defaults = custom_target('gtk4-defaults',
  input: defaults_json,
  output: 'hyprnux-defaults.css',
  command: [python, gen_defaults, '--values', '@INPUT@', '--gtk4-css', '@OUTPUT@'],
  depend_files: ['tools/hxvalues.py', 'tools/gen-defaults.py'],
)

# GTK3: one compiled stylesheet per variant, installed under both themes
# (gtk.css = the theme's own variant, gtk-dark.css = its dark variant).
gtk3_css = {}
foreach variant : ['light', 'dark']
  entry = variant == 'light' ? 'src/gtk3/gtk.scss' : 'src/gtk3/gtk-dark.scss'
  gtk3_css += {variant: custom_target('gtk3-' + variant,
    input: entry,
    output: 'gtk3-' + variant + '.css',
    command: [sass, scss_args, '@INPUT@', '@OUTPUT@'],
    depends: tokens,
    depend_files: scss_sources,
  )}
endforeach

# GTK4: upstream's libadwaita tweaks, compiled from its own sass.
gtk4_tweaks = custom_target('gtk4-tweaks',
  input: 'upstream/sass/gtk4/libadwaita-tweaks.scss',
  output: 'libadwaita-tweaks.css',
  command: [sass, scss_args, '@INPUT@', '@OUTPUT@'],
  depend_files: scss_sources,
)

gtk4_assets = files(
  'upstream/assets/bullet-symbolic.svg',
  'upstream/assets/check-symbolic.svg',
  'upstream/assets/dash-symbolic.svg',
  'upstream/assets/devel-symbolic.svg',
)

foreach name, theme_dir : themes
  gtk3_dir = theme_dir / 'gtk-3.0'
  gtk4_dir = theme_dir / 'gtk-4.0'

  index = configure_file(
    input: 'src/index.theme.in',
    output: 'index.theme.' + name,
    configuration: {'VariantThemeName': name},
  )
  install_data(index, install_dir: theme_dir, rename: 'index.theme')

  install_subdir('upstream/assets', install_dir: gtk3_dir, strip_directory: false)

  install_data('src/gtk4/gtk.css', install_dir: gtk4_dir)
  install_data('src/gtk4/gtk.css', install_dir: gtk4_dir, rename: 'gtk-dark.css')
  install_data('upstream/theme-light/gtk4/libadwaita.css', install_dir: gtk4_dir)
  install_data('src/gtk4/hyprnux-layer.css', install_dir: gtk4_dir)
  install_data(gtk4_assets, install_dir: gtk4_dir / 'assets')
endforeach

# gtk-3.0/gtk.css and gtk-dark.css, one build dir per theme.
subdir('meson/Hyprnux')
subdir('meson/Hyprnux-dark')

# GIMP's system folder for a Hyprnux session (GIMP3_SYSCONFDIR, set by the hyprland.d drop-in
# below): our gimprc, and a link to every other file of GIMP's own folder
# (tools/check-gimp-sysconf.py checks the list).
gimp_dir = datadir / 'hyprnux' / 'gimp' / '3.0'
install_data('gimp/gimprc', install_dir: gimp_dir)
foreach f : ['controllerrc', 'gimp.css', 'sessionrc', 'templaterc', 'toolrc', 'unitrc']
  install_symlink(f, install_dir: gimp_dir, pointing_to: '/etc/gimp/3.0' / f)
endforeach
install_data('hyprland/hyprnux-gtk-theme.lua', install_dir: datadir / 'hyprnux' / 'hyprland.d',
  rename: '40-hyprnux-gtk-theme.lua')

install_data('upstream/LICENSE',
  install_dir: datadir / 'licenses' / meson.project_name(),
  rename: 'LICENSE.adw-gtk3')

test('check-upstream-entries', python,
  args: files('tools/check-upstream-entries.py'))
test('gen-defaults-runs', python,
  args: [files('tools/gen-defaults.py'), '--values', defaults_json, '--scss', '/dev/null'])
# The GTK3 radius layer hyprnux-desktop-sync embeds is what this theme compiles to.
test('radius-layer-current', python,
  args: [files('tools/gen-radius-layer.py'), '--check', '--work', meson.current_build_dir() / 'radius-layer'],
  timeout: 300)
test('check-chrome-sizes', python,
  args: [files('tools/check-chrome-sizes.py'), gtk3_css['light'], files('src/gtk4/hyprnux-layer.css')])
