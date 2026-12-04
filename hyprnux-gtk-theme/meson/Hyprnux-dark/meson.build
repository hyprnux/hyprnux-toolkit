# Theme 'Hyprnux-dark': its own variant is gtk.css, the dark variant gtk-dark.css.
# A separate build dir per theme lets both install files of the same name.
gtk3_dir = themes['Hyprnux-dark'] / 'gtk-3.0'
gtk4_dir = themes['Hyprnux-dark'] / 'gtk-4.0'

foreach spec : [
  [gtk3_css['dark'], 'gtk.css', gtk3_dir],
  [gtk3_css['dark'], 'gtk-dark.css', gtk3_dir],
  [gtk4_tweaks, 'libadwaita-tweaks.css', gtk4_dir],
  [gtk4_defaults, 'hyprnux-defaults.css', gtk4_dir],
]
  custom_target('Hyprnux-dark-' + spec[1],
    input: spec[0],
    output: spec[1],
    command: [copy, '@INPUT@', '@OUTPUT@'],
    install: true,
    install_dir: spec[2],
  )
endforeach
