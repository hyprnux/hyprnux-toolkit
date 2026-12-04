#!/usr/bin/env python3
"""GTK3 gallery: every control family of docs/third-party-theming.md, statically.

    gtk3-gallery.py [--page N] [--open-popover] [--quit-after SECONDS]

Pages: 0 controls, 1 lists and navigation, 2 text and scrolling.
The window title starts with "Hyprnux Gallery" so compositor rules can match it.
Nothing is read from or written to any config; the theme comes from the environment
(GTK_THEME, GTK3 settings.ini) exactly as for any other GTK3 app.
"""

import argparse
import sys

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk  # noqa: E402

PAGES = ["Controls", "Lists and navigation", "Text and scrolling"]


def framed(title, child):
    """A titled section; the title is a plain heading label."""
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
    label = Gtk.Label(label=title, xalign=0)
    label.get_style_context().add_class("heading")
    box.pack_start(label, False, False, 0)
    box.pack_start(child, False, False, 0)
    return box


def hbox(*children, spacing=8):
    box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=spacing)
    for child in children:
        box.pack_start(child, False, False, 0)
    return box


def vbox(*children, spacing=10):
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=spacing)
    for child in children:
        box.pack_start(child, False, False, 0)
    return box


def button(label, css=None, sensitive=True):
    widget = Gtk.Button(label=label)
    if css:
        widget.get_style_context().add_class(css)
    widget.set_sensitive(sensitive)
    return widget


class Gallery(Gtk.ApplicationWindow):
    def __init__(self, app, args):
        super().__init__(application=app, title="Hyprnux Gallery (GTK3)")
        self.set_default_size(1100, 720)
        self.args = args
        self.focus_button = None
        self.popover_button = None

        header = Gtk.HeaderBar(show_close_button=True, title="Hyprnux Gallery")
        header.set_subtitle("GTK3")
        header.pack_start(button("Open"))
        header.pack_end(self.build_menu_button())
        self.set_titlebar(header)

        self.stack = Gtk.Stack()
        for name, build in zip(PAGES, (self.page_controls, self.page_lists, self.page_text)):
            self.stack.add_titled(build(), name, name)
        switcher = Gtk.StackSwitcher(stack=self.stack, halign=Gtk.Align.CENTER)
        header.set_custom_title(switcher)

        self.add(self.stack)

    def select_page(self):
        """GTK3 ignores set_visible_child on a child that is not shown yet, so this runs
        after show_all()."""
        self.stack.set_visible_child_name(PAGES[max(0, min(self.args.page, len(PAGES) - 1))])

    def build_menu_button(self):
        menu = Gtk.Menu()
        for label in ("New window", "Preferences", "About"):
            menu.append(Gtk.MenuItem(label=label))
        menu.append(Gtk.SeparatorMenuItem())
        check = Gtk.CheckMenuItem(label="Show hidden files")
        check.set_active(True)
        menu.append(check)
        menu.show_all()
        self.menu_button = Gtk.MenuButton(popup=menu, image=Gtk.Image.new_from_icon_name(
            "open-menu-symbolic", Gtk.IconSize.BUTTON))
        return self.menu_button

    def scrolled(self, child):
        scroll = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER)
        child.set_border_width(24)
        scroll.add(child)
        return scroll

    def page_controls(self):
        self.focus_button = button("Keyboard focus")
        buttons = hbox(
            button("Default"),
            button("Suggested", "suggested-action"),
            button("Destructive", "destructive-action"),
            button("Flat", "flat"),
            button("Disabled", sensitive=False),
            self.focus_button,
        )

        toggles = hbox(
            Gtk.ToggleButton(label="Toggle off"),
            self.toggle_on("Toggle on"),
            Gtk.LinkButton.new_with_label("https://example.org", "Link button"),
        )

        linked = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL)
        linked.get_style_context().add_class("linked")
        for label in ("Left", "Middle", "Right"):
            linked.pack_start(Gtk.Button(label=label), False, False, 0)

        empty = Gtk.Entry(placeholder_text="Placeholder text", width_chars=22)
        filled = Gtk.Entry(text="Filled entry", width_chars=22)
        self.entry_two = Gtk.Entry(text="Second entry", width_chars=22)
        disabled = Gtk.Entry(text="Disabled entry", width_chars=22, sensitive=False)
        error = Gtk.Entry(text="Error entry", width_chars=22)
        error.get_style_context().add_class("error")
        search = Gtk.SearchEntry(text="Search", width_chars=22)
        spin = Gtk.SpinButton.new_with_range(0, 100, 1)
        spin.set_value(42)

        def check(label, active, sensitive=True):
            widget = Gtk.CheckButton(label=label, active=active, sensitive=sensitive)
            return widget

        radio_a = Gtk.RadioButton(label="Radio on")
        radio_b = Gtk.RadioButton.new_with_label_from_widget(radio_a, "Radio off")
        radio_c = Gtk.RadioButton.new_with_label_from_widget(radio_a, "Radio disabled")
        radio_c.set_sensitive(False)
        marks = hbox(
            check("Check on", True), check("Check off", False),
            check("Check disabled", True, False), radio_a, radio_b, radio_c,
            spacing=16,
        )

        switches = hbox(
            Gtk.Switch(active=True), Gtk.Switch(active=False),
            Gtk.Switch(active=True, sensitive=False), Gtk.Switch(active=False, sensitive=False),
            spacing=16,
        )

        scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 1)
        scale.set_value(60)
        scale.set_size_request(240, -1)
        scale_marks = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 10)
        scale_marks.set_value(30)
        scale_marks.set_size_request(240, -1)
        scale_marks.add_mark(0, Gtk.PositionType.BOTTOM, "0")
        scale_marks.add_mark(50, Gtk.PositionType.BOTTOM, "50")
        scale_marks.add_mark(100, Gtk.PositionType.BOTTOM, "100")
        scale_off = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 1)
        scale_off.set_value(20)
        scale_off.set_sensitive(False)
        scale_off.set_size_request(240, -1)

        progress = Gtk.ProgressBar(fraction=0.6)
        progress_text = Gtk.ProgressBar(fraction=0.3, show_text=True, text="30 %")
        level = Gtk.LevelBar.new_for_interval(0, 10)
        level.set_value(7)

        combo = Gtk.ComboBoxText()
        for item in ("First choice", "Second choice", "Third choice"):
            combo.append_text(item)
        combo.set_active(1)
        combo_off = Gtk.ComboBoxText(sensitive=False)
        combo_off.append_text("Disabled combo")
        combo_off.set_active(0)
        combo_entry = Gtk.ComboBoxText.new_with_entry()
        combo_entry.append_text("Editable")
        combo_entry.set_active(0)

        tooltip = Gtk.Button(label="Hover for a tooltip")
        tooltip.set_tooltip_text("This is a tooltip")
        self.popover_button = Gtk.MenuButton(label="Popover")
        popover = Gtk.Popover()
        pop_box = vbox(Gtk.Label(label="Popover title", xalign=0),
                       Gtk.ModelButton(text="First action"),
                       Gtk.ModelButton(text="Second action"),
                       Gtk.Separator(),
                       Gtk.CheckButton(label="An option"),
                       spacing=6)
        pop_box.set_border_width(10)
        pop_box.show_all()
        popover.add(pop_box)
        self.popover_button.set_popover(popover)
        self.popover = popover

        info = Gtk.InfoBar(message_type=Gtk.MessageType.WARNING, show_close_button=True)
        info.get_content_area().add(Gtk.Label(label="An info bar with a warning"))
        info.set_revealed(True)

        left = vbox(
            framed("Buttons", buttons),
            framed("Toggles, link, linked group", hbox(toggles, linked, spacing=24)),
            framed("Entries", vbox(hbox(empty, filled, spacing=12),
                                   hbox(self.entry_two, disabled, spacing=12),
                                   hbox(error, search, spacing=12), spacing=8)),
            framed("Check and radio", marks),
            framed("Switches (on, off, disabled)", switches),
            spacing=22,
        )
        right = vbox(
            framed("Spin button", spin),
            framed("Scales", vbox(scale, scale_marks, scale_off, spacing=6)),
            framed("Progress and level", vbox(progress, progress_text, level, spacing=8)),
            framed("Combo boxes", hbox(combo, combo_off, combo_entry)),
            framed("Tooltip, popover", hbox(tooltip, self.popover_button)),
            framed("Info bar", info),
            spacing=22,
        )
        page = hbox(left, right, spacing=48)
        return self.scrolled(page)

    @staticmethod
    def toggle_on(label):
        widget = Gtk.ToggleButton(label=label)
        widget.set_active(True)
        return widget

    def page_lists(self):
        # Sidebar with a selected row, next to a tree with column headers.
        sidebar = Gtk.ListBox(selection_mode=Gtk.SelectionMode.SINGLE)
        sidebar.get_style_context().add_class("navigation-sidebar")
        for icon, label in (("folder-symbolic", "Home"), ("document-open-recent-symbolic", "Recent"),
                            ("starred-symbolic", "Starred"), ("user-trash-symbolic", "Trash"),
                            ("network-workgroup-symbolic", "Network")):
            row = Gtk.ListBoxRow()
            row.add(hbox(Gtk.Image.new_from_icon_name(icon, Gtk.IconSize.MENU),
                         Gtk.Label(label=label, xalign=0), spacing=10))
            row.get_child().set_border_width(6)
            sidebar.add(row)
        sidebar.select_row(sidebar.get_row_at_index(1))
        side_scroll = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER, width_request=190)
        side_scroll.add(sidebar)
        side_scroll.get_style_context().add_class("sidebar")

        store = Gtk.ListStore(str, str, int, bool)
        for i in range(1, 31):
            store.append([f"Item {i}", ("Document", "Folder", "Image")[i % 3], i * 137 % 900, i % 4 == 0])
        tree = Gtk.TreeView(model=store)
        tree.set_grid_lines(Gtk.TreeViewGridLines.NONE)
        tree.append_column(Gtk.TreeViewColumn("Name", Gtk.CellRendererText(), text=0))
        tree.append_column(Gtk.TreeViewColumn("Kind", Gtk.CellRendererText(), text=1))
        tree.append_column(Gtk.TreeViewColumn("Size (KB)", Gtk.CellRendererText(), text=2))
        toggle = Gtk.CellRendererToggle()
        tree.append_column(Gtk.TreeViewColumn("Shared", toggle, active=3))
        for column in tree.get_columns():
            column.set_resizable(True)
            column.set_expand(True)
        tree.get_selection().select_path(Gtk.TreePath.new_from_string("2"))
        tree_scroll = Gtk.ScrolledWindow(hexpand=True, vexpand=True)
        tree_scroll.set_shadow_type(Gtk.ShadowType.IN)
        tree_scroll.add(tree)

        # Icon view and a list box with separators and a disabled row.
        icons = Gtk.ListBox(selection_mode=Gtk.SelectionMode.MULTIPLE)
        icons.get_style_context().add_class("boxed-list")
        for i, label in enumerate(("Selected row", "Second selected", "Plain row", "Insensitive row")):
            row = Gtk.ListBoxRow(sensitive=(i != 3))
            lab = Gtk.Label(label=label, xalign=0, margin=8)
            row.add(lab)
            icons.add(row)
        icons.select_row(icons.get_row_at_index(0))
        icons.select_row(icons.get_row_at_index(1))

        notebook = Gtk.Notebook()
        for i in range(1, 4):
            notebook.append_page(Gtk.Label(label=f"Content of tab {i}", margin=24), Gtk.Label(label=f"Tab {i}"))
        notebook.set_size_request(-1, 110)

        expander = Gtk.Expander(label="Expander", expanded=True)
        expander.add(Gtk.Label(label="Expanded content", xalign=0, margin=8))

        frame = Gtk.Frame(label="Frame")
        frame.add(Gtk.Label(label="Framed content", margin=12))

        right = vbox(tree_scroll, spacing=12)
        right.set_child_packing(tree_scroll, True, True, 0, Gtk.PackType.START)
        lower = hbox(vbox(icons, expander, spacing=12), vbox(notebook, frame, spacing=12), spacing=24)
        right.pack_start(lower, False, False, 0)

        page = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=0)
        page.pack_start(side_scroll, False, False, 0)
        page.pack_start(Gtk.Separator(orientation=Gtk.Orientation.VERTICAL), False, False, 0)
        right.set_border_width(16)
        page.pack_start(right, True, True, 0)
        return page

    def page_text(self):
        # A long list so vertical scrollbars show, plus a text view.
        listbox = Gtk.ListBox(selection_mode=Gtk.SelectionMode.NONE)
        for i in range(1, 61):
            row = Gtk.ListBoxRow()
            row.add(hbox(Gtk.Label(label=f"Row {i}", xalign=0, hexpand=True),
                         Gtk.Switch(active=i % 2 == 0), spacing=12))
            row.get_child().set_border_width(8)
            listbox.add(row)
        list_scroll = Gtk.ScrolledWindow(hexpand=True, vexpand=True)
        list_scroll.set_shadow_type(Gtk.ShadowType.IN)
        list_scroll.add(listbox)

        text = Gtk.TextView(wrap_mode=Gtk.WrapMode.WORD, left_margin=8, right_margin=8,
                            top_margin=8, bottom_margin=8)
        text.get_buffer().set_text(("The quick brown fox jumps over the lazy dog. " * 8 + "\n\n") * 6)
        text.get_buffer().select_range(text.get_buffer().get_iter_at_offset(20),
                                       text.get_buffer().get_iter_at_offset(60))
        text_scroll = Gtk.ScrolledWindow(hexpand=True, vexpand=True)
        text_scroll.set_shadow_type(Gtk.ShadowType.IN)
        text_scroll.add(text)

        page = hbox(list_scroll, text_scroll, spacing=16)
        page.set_border_width(24)
        page.set_child_packing(list_scroll, True, True, 0, Gtk.PackType.START)
        page.set_child_packing(text_scroll, True, True, 0, Gtk.PackType.START)
        return page

    def present_states(self):
        """Called once mapped: states GTK only draws after realization."""
        self.set_focus_visible(True)  # draw focus rings without keyboard use
        if self.stack.get_visible_child_name() == PAGES[0]:
            self.focus_button.grab_focus()
        if self.args.open_popover:
            self.popover_button.set_active(True) if self.stack.get_visible_child_name() == PAGES[0] \
                else self.menu_button.set_active(True)
        return False


class App(Gtk.Application):
    def __init__(self, args):
        super().__init__(application_id="org.hyprnux.GtkGallery3")
        self.args = args

    def do_activate(self):
        window = Gallery(self, self.args)
        window.show_all()
        window.select_page()
        GLib.idle_add(window.present_states)
        if self.args.quit_after:
            GLib.timeout_add_seconds(self.args.quit_after, self.quit)


def main():
    parser = argparse.ArgumentParser(description="Hyprnux GTK3 gallery")
    parser.add_argument("--page", type=int, default=0, help="0 controls, 1 lists, 2 text")
    parser.add_argument("--open-popover", action="store_true", help="open a popover at start")
    parser.add_argument("--quit-after", type=int, default=0, metavar="SECONDS")
    args = parser.parse_args()
    return App(args).run([sys.argv[0]])


if __name__ == "__main__":
    sys.exit(main())
