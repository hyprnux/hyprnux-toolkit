#!/usr/bin/env python3
"""GTK4 gallery: every control family of docs/third-party-theming.md, statically.

    gtk4-gallery.py [--adw] [--page N|NAME] [--open-popover] [--quit-after SECONDS]

Without --adw it is a plain Gtk.Application (what a GTK4 app without libadwaita
looks like under the theme). With --adw it is an Adw.Application and adds the
libadwaita pages: preferences rows and a navigation split view.

Pages: 0 controls, 1 lists, 2 text and scrolling; with --adw also 3 preferences
and 4 split view. --page takes the index or the page name (case-insensitive, "split
view" as "split-view"); an unknown page is an error, never a silent fallback. The window title starts with "Hyprnux Gallery" so compositor
rules can match it. Nothing is read from or written to any config.
"""

import argparse
import sys

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gio, GLib, GObject, Gtk  # noqa: E402

ADW = "--adw" in sys.argv
if ADW:
    gi.require_version("Adw", "1")
    from gi.repository import Adw  # noqa: E402

BaseApp = Adw.Application if ADW else Gtk.Application
BaseWindow = Adw.ApplicationWindow if ADW else Gtk.ApplicationWindow

PAGES = ["Controls", "Lists", "Text"] + (["Preferences", "Split view"] if ADW else [])


def box(*children, vertical=False, spacing=8):
    widget = Gtk.Box(orientation=Gtk.Orientation.VERTICAL if vertical else Gtk.Orientation.HORIZONTAL,
                     spacing=spacing)
    for child in children:
        widget.append(child)
    return widget


def section(title, child):
    heading = Gtk.Label(label=title, xalign=0)
    heading.add_css_class("heading")
    return box(heading, child, vertical=True)


def button(label, css=None, sensitive=True):
    widget = Gtk.Button(label=label, sensitive=sensitive)
    if css:
        widget.add_css_class(css)
    return widget


class Row(GObject.Object):
    """One row of the column view."""

    def __init__(self, name, kind, size, shared):
        super().__init__()
        self.name, self.kind, self.size, self.shared = name, kind, size, shared


def label_column(view, title, attr):
    factory = Gtk.SignalListItemFactory()
    factory.connect("setup", lambda _f, item: item.set_child(Gtk.Label(xalign=0)))
    factory.connect("bind", lambda _f, item: item.get_child().set_label(str(getattr(item.get_item(), attr))))
    column = Gtk.ColumnViewColumn(title=title, factory=factory, expand=True, resizable=True)
    view.append_column(column)


class Gallery(BaseWindow):
    def __init__(self, app, args):
        super().__init__(application=app, title="Hyprnux Gallery (GTK4%s)" % (" + libadwaita" if ADW else ""))
        self.set_default_size(1100, 720)
        self.args = args
        self.popover_button = None
        self.focus_button = None

        self.menu_button = Gtk.MenuButton(icon_name="open-menu-symbolic")
        self.menu_button.set_popover(self.menu_popover())

        self.stack = Adw.ViewStack() if ADW else Gtk.Stack()
        builders = [self.page_controls, self.page_lists, self.page_text]
        if ADW:
            builders += [self.page_preferences, self.page_split]
        for name, build in zip(PAGES, builders):
            self.stack.add_titled(build(), name, name)

        if ADW:
            switcher = Adw.ViewSwitcher(stack=self.stack, policy=Adw.ViewSwitcherPolicy.WIDE)
            header = Adw.HeaderBar(title_widget=switcher)
            self.toasts = Adw.ToastOverlay(child=self.stack)
            toast_button = button("Toast")
            toast_button.connect("clicked", lambda *_: self.toasts.add_toast(Adw.Toast(title="A toast")))
            header.pack_start(toast_button)
            header.pack_end(self.menu_button)
            view = Adw.ToolbarView(content=self.toasts)
            view.add_top_bar(header)
            self.set_content(view)
        else:
            header = Gtk.HeaderBar()
            header.set_title_widget(Gtk.StackSwitcher(stack=self.stack))
            header.pack_start(button("Open"))
            header.pack_end(self.menu_button)
            self.set_titlebar(header)
            self.set_child(self.stack)

        self.stack.set_visible_child_name(PAGES[args.page])

    def menu_popover(self):
        menu = Gio.Menu()
        menu.append("New window", "app.none")
        menu.append("Preferences", "app.none")
        about = Gio.Menu()
        about.append("About", "app.none")
        menu.append_section(None, about)
        return Gtk.PopoverMenu.new_from_model(menu)

    @staticmethod
    def scrolled(child):
        child.set_margin_top(24)
        child.set_margin_bottom(24)
        child.set_margin_start(24)
        child.set_margin_end(24)
        return Gtk.ScrolledWindow(child=child, hscrollbar_policy=Gtk.PolicyType.NEVER)

    def page_controls(self):
        self.focus_button = button("Keyboard focus")
        buttons = box(
            button("Default"), button("Suggested", "suggested-action"),
            button("Destructive", "destructive-action"), button("Flat", "flat"),
            button("Pill", "pill"), button("Disabled", sensitive=False), self.focus_button,
        )
        toggle_on = Gtk.ToggleButton(label="Toggle on", active=True)
        linked = box(*(Gtk.Button(label=t) for t in ("Left", "Middle", "Right")), spacing=0)
        linked.add_css_class("linked")
        toggles = box(Gtk.ToggleButton(label="Toggle off"), toggle_on,
                      Gtk.LinkButton.new_with_label("https://example.org", "Link button"),
                      linked, spacing=16)

        error = Gtk.Entry(text="Error entry")
        error.add_css_class("error")
        entries = box(
            box(Gtk.Entry(placeholder_text="Placeholder text"), Gtk.Entry(text="Filled entry"), spacing=12),
            box(Gtk.Entry(text="Second entry"), Gtk.Entry(text="Disabled entry", sensitive=False), spacing=12),
            box(error, Gtk.SearchEntry(text="Search"), spacing=12),
            box(Gtk.PasswordEntry(show_peek_icon=True, placeholder_text="Password"), spacing=12),
            vertical=True,
        )

        radio_a = Gtk.CheckButton(label="Radio on", active=True)
        radio_b = Gtk.CheckButton(label="Radio off", group=radio_a)
        radio_c = Gtk.CheckButton(label="Radio disabled", group=radio_a, sensitive=False)
        marks = box(
            Gtk.CheckButton(label="Check on", active=True), Gtk.CheckButton(label="Check off"),
            Gtk.CheckButton(label="Check disabled", active=True, sensitive=False),
            radio_a, radio_b, radio_c, spacing=16,
        )
        switches = box(
            Gtk.Switch(active=True, valign=Gtk.Align.CENTER), Gtk.Switch(valign=Gtk.Align.CENTER),
            Gtk.Switch(active=True, sensitive=False, valign=Gtk.Align.CENTER),
            Gtk.Switch(sensitive=False, valign=Gtk.Align.CENTER), spacing=16,
        )

        def scale(value, marks=False, sensitive=True):
            widget = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 1)
            widget.set_value(value)
            widget.set_size_request(240, -1)
            widget.set_sensitive(sensitive)
            if marks:
                for at in (0, 50, 100):
                    widget.add_mark(at, Gtk.PositionType.BOTTOM, str(at))
            return widget

        spin = Gtk.SpinButton.new_with_range(0, 100, 1)
        spin.set_value(42)
        level = Gtk.LevelBar.new_for_interval(0, 10)
        level.set_value(7)
        progress = box(
            Gtk.ProgressBar(fraction=0.6), Gtk.ProgressBar(fraction=0.3, show_text=True, text="30 %"),
            level, vertical=True,
        )

        dropdown = Gtk.DropDown.new_from_strings(["First choice", "Second choice", "Third choice"])
        dropdown.set_selected(1)
        dropdown_off = Gtk.DropDown.new_from_strings(["Disabled dropdown"])
        dropdown_off.set_sensitive(False)

        tooltip = button("Hover for a tooltip")
        tooltip.set_tooltip_text("This is a tooltip")
        self.popover_button = Gtk.MenuButton(label="Popover")
        content = box(Gtk.Label(label="Popover title", xalign=0), Gtk.Button(label="First action", css_classes=["flat"]),
                      Gtk.Button(label="Second action", css_classes=["flat"]), Gtk.Separator(),
                      Gtk.CheckButton(label="An option"), vertical=True, spacing=6)
        self.popover_button.set_popover(Gtk.Popover(child=content))

        info = Gtk.InfoBar(message_type=Gtk.MessageType.WARNING, show_close_button=True, revealed=True)
        info.add_child(Gtk.Label(label="An info bar with a warning"))

        left = box(
            section("Buttons", buttons), section("Toggles, link, linked group", toggles),
            section("Entries", entries), section("Check and radio", marks),
            section("Switches (on, off, disabled)", switches), vertical=True, spacing=22,
        )
        right = box(
            section("Spin button", spin),
            section("Scales", box(scale(60), scale(30, marks=True), scale(20, sensitive=False), vertical=True)),
            section("Progress and level", progress),
            section("Dropdowns", box(dropdown, dropdown_off)),
            section("Tooltip, popover", box(tooltip, self.popover_button)),
            section("Info bar", info), vertical=True, spacing=22,
        )
        return self.scrolled(box(left, right, spacing=48))

    def page_lists(self):
        sidebar = Gtk.ListBox(selection_mode=Gtk.SelectionMode.SINGLE)
        sidebar.add_css_class("navigation-sidebar")
        for icon, label in (("folder-symbolic", "Home"), ("document-open-recent-symbolic", "Recent"),
                            ("starred-symbolic", "Starred"), ("user-trash-symbolic", "Trash"),
                            ("network-workgroup-symbolic", "Network")):
            row = box(Gtk.Image.new_from_icon_name(icon), Gtk.Label(label=label, xalign=0), spacing=10)
            sidebar.append(row)
        sidebar.select_row(sidebar.get_row_at_index(1))
        side = Gtk.ScrolledWindow(child=sidebar, hscrollbar_policy=Gtk.PolicyType.NEVER, width_request=190)
        side.add_css_class("sidebar-pane")

        store = Gio.ListStore(item_type=Row)
        for i in range(1, 31):
            store.append(Row(f"Item {i}", ("Document", "Folder", "Image")[i % 3], i * 137 % 900,
                             "yes" if i % 4 == 0 else "no"))
        selection = Gtk.SingleSelection(model=store)
        selection.set_selected(2)
        table = Gtk.ColumnView(model=selection, show_row_separators=True)
        for title, attr in (("Name", "name"), ("Kind", "kind"), ("Size (KB)", "size"), ("Shared", "shared")):
            label_column(table, title, attr)
        table_scroll = Gtk.ScrolledWindow(child=table, hexpand=True, vexpand=True)

        rows = Gtk.ListBox(selection_mode=Gtk.SelectionMode.MULTIPLE)
        rows.add_css_class("boxed-list")
        for i, text in enumerate(("Selected row", "Second selected", "Plain row", "Insensitive row")):
            row = Gtk.ListBoxRow(child=Gtk.Label(label=text, xalign=0, margin_top=8, margin_bottom=8,
                                                 margin_start=8, margin_end=8), activatable=True)
            row.set_sensitive(i != 3)
            rows.append(row)
        rows.select_row(rows.get_row_at_index(0))
        rows.select_row(rows.get_row_at_index(1))

        notebook = Gtk.Notebook()
        for i in range(1, 4):
            notebook.append_page(Gtk.Label(label=f"Content of tab {i}", margin_top=24, margin_bottom=24),
                                 Gtk.Label(label=f"Tab {i}"))
        notebook.set_size_request(-1, 110)
        expander = Gtk.Expander(label="Expander", expanded=True, child=Gtk.Label(label="Expanded content", xalign=0))
        frame = Gtk.Frame(label="Frame", child=Gtk.Label(label="Framed content", margin_top=12, margin_bottom=12))

        lower = box(box(rows, expander, vertical=True, spacing=12),
                    box(notebook, frame, vertical=True, spacing=12), spacing=24)
        lower.set_homogeneous(True)
        right = box(table_scroll, lower, vertical=True, spacing=12)
        for side_margin in ("top", "bottom", "start", "end"):
            getattr(right, f"set_margin_{side_margin}")(16)
        right.set_hexpand(True)
        return box(side, Gtk.Separator(orientation=Gtk.Orientation.VERTICAL), right, spacing=0)

    def page_text(self):
        listbox = Gtk.ListBox(selection_mode=Gtk.SelectionMode.NONE)
        for i in range(1, 61):
            row = box(Gtk.Label(label=f"Row {i}", xalign=0, hexpand=True),
                      Gtk.Switch(active=i % 2 == 0, valign=Gtk.Align.CENTER), spacing=12)
            for side_margin in ("top", "bottom", "start", "end"):
                getattr(row, f"set_margin_{side_margin}")(8)
            listbox.append(row)
        list_scroll = Gtk.ScrolledWindow(child=listbox, hexpand=True, vexpand=True)
        list_scroll.add_css_class("frame")

        text = Gtk.TextView(wrap_mode=Gtk.WrapMode.WORD, left_margin=8, right_margin=8, top_margin=8, bottom_margin=8)
        buffer = text.get_buffer()
        buffer.set_text(("The quick brown fox jumps over the lazy dog. " * 8 + "\n\n") * 6)
        buffer.select_range(buffer.get_iter_at_offset(20), buffer.get_iter_at_offset(60))
        text_scroll = Gtk.ScrolledWindow(child=text, hexpand=True, vexpand=True)
        text_scroll.add_css_class("frame")

        page = box(list_scroll, text_scroll, spacing=16)
        page.set_homogeneous(True)
        for side_margin in ("top", "bottom", "start", "end"):
            getattr(page, f"set_margin_{side_margin}")(24)
        return page

    # libadwaita pages -------------------------------------------------------

    def page_preferences(self):
        page = Adw.PreferencesPage()

        group = Adw.PreferencesGroup(title="Rows", description="Action, switch, combo and entry rows")
        action = Adw.ActionRow(title="Action row", subtitle="With a subtitle and a suffix button", activatable=True)
        action.add_suffix(button("Suffix", "flat"))
        action.add_prefix(Gtk.Image.new_from_icon_name("folder-symbolic"))
        group.add(action)
        switch = Adw.SwitchRow(title="Switch row", subtitle="On", active=True)
        group.add(switch)
        group.add(Adw.SwitchRow(title="Switch row off"))
        combo = Adw.ComboRow(title="Combo row", model=Gtk.StringList.new(["First", "Second", "Third"]))
        group.add(combo)
        group.add(Adw.EntryRow(title="Entry row", text="Some text"))
        group.add(Adw.PasswordEntryRow(title="Password row"))
        group.add(Adw.SpinRow.new_with_range(0, 100, 1))
        expander = Adw.ExpanderRow(title="Expander row", subtitle="Contains rows", expanded=True)
        expander.add_row(Adw.ActionRow(title="Nested row"))
        expander.add_row(Adw.ActionRow(title="Another nested row"))
        group.add(expander)
        disabled = Adw.ActionRow(title="Insensitive row", subtitle="Disabled", sensitive=False)
        group.add(disabled)
        page.add(group)

        buttons = Adw.PreferencesGroup(title="Dialogs and banners")
        dialog_button = button("Show an alert dialog", "suggested-action")
        dialog_button.connect("clicked", self.show_dialog)
        holder = box(dialog_button, spacing=8)
        holder.set_halign(Gtk.Align.START)
        buttons.add(holder)
        banner = Adw.Banner(title="A banner", button_label="Action", revealed=True)
        buttons.add(banner)
        status = Adw.StatusPage(title="Status page", description="Icon, title and description",
                                icon_name="emblem-ok-symbolic")
        status.set_size_request(-1, 220)
        buttons.add(status)
        page.add(buttons)
        return page

    def show_dialog(self, *_):
        dialog = Adw.AlertDialog(heading="Delete the file?", body="This cannot be undone.")
        dialog.add_response("cancel", "Cancel")
        dialog.add_response("delete", "Delete")
        dialog.set_response_appearance("delete", Adw.ResponseAppearance.DESTRUCTIVE)
        dialog.set_default_response("cancel")
        dialog.present(self)

    def page_split(self):
        sidebar_list = Gtk.ListBox()
        sidebar_list.add_css_class("navigation-sidebar")
        for label in ("General", "Appearance", "Privacy", "Network", "About"):
            sidebar_list.append(Gtk.Label(label=label, xalign=0, margin_top=8, margin_bottom=8))
        sidebar_list.select_row(sidebar_list.get_row_at_index(1))
        side_view = Adw.ToolbarView(content=Gtk.ScrolledWindow(child=sidebar_list))
        side_view.add_top_bar(Adw.HeaderBar(title_widget=Gtk.Label(label="Settings", css_classes=["title"])))
        sidebar = Adw.NavigationPage(child=side_view, title="Settings")

        content_view = Adw.ToolbarView(content=Adw.StatusPage(
            title="Appearance", description="The selected sidebar row, above, is a pill.",
            icon_name="preferences-desktop-appearance-symbolic"))
        content_view.add_top_bar(Adw.HeaderBar())
        content = Adw.NavigationPage(child=content_view, title="Appearance")

        split = Adw.NavigationSplitView(sidebar=sidebar, content=content)
        split.set_min_sidebar_width(220)
        return split

    def present_states(self):
        """Called once mapped: states GTK only draws after realization."""
        self.set_focus_visible(True)  # draw focus rings without keyboard use
        on_controls = self.stack.get_visible_child_name() == PAGES[0]
        if on_controls:
            self.focus_button.grab_focus()
        if self.args.open_popover:
            (self.popover_button if on_controls else self.menu_button).popup()
        return False


class App(BaseApp):
    def __init__(self, args):
        super().__init__(application_id="org.hyprnux.GtkGallery4" + ("Adw" if ADW else ""))
        self.args = args

    def do_activate(self):
        window = Gallery(self, self.args)
        window.present()
        GLib.idle_add(window.present_states)
        if self.args.quit_after:
            GLib.timeout_add_seconds(self.args.quit_after, self.quit)


def page_index(value):
    """Index of the page `value` names: a number, or a page name."""
    names = [name.lower().replace(" ", "-") for name in PAGES]
    wanted = value.lower().replace(" ", "-")
    index = int(wanted) if wanted.isdigit() else names.index(wanted) if wanted in names else -1
    if not 0 <= index < len(PAGES):
        raise argparse.ArgumentTypeError("no page %r, pages are: %s" % (
            value, ", ".join("%d %s" % (i, name) for i, name in enumerate(names))))
    return index


def main():
    parser = argparse.ArgumentParser(description="Hyprnux GTK4 gallery")
    parser.add_argument("--adw", action="store_true", help="run as an Adw.Application with libadwaita widgets")
    parser.add_argument("--page", type=page_index, default=0, metavar="N|NAME",
                        help="page index or name, see the module docstring")
    parser.add_argument("--open-popover", action="store_true", help="open a popover at start")
    parser.add_argument("--quit-after", type=int, default=0, metavar="SECONDS")
    args = parser.parse_args()
    return App(args).run([sys.argv[0]])


if __name__ == "__main__":
    sys.exit(main())
