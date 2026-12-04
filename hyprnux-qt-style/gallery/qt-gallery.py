#!/usr/bin/env python3
"""Hyprnux Gallery Qt: every control family in every state, like a widget factory.

    qt-gallery.py                       show the window
    qt-gallery.py --open-menu           pop the File menu at start
    qt-gallery.py --quit-after N        quit after N seconds
    qt-gallery.py --grab out.png        render offscreen-friendly, save and quit
                                        (also out-views.png, out-surfaces.png and,
                                        with --open-menu, out-menu.png)
    qt-gallery.py --backdrop SPEC       backdrop under the translucent window in a
                                        grab: `wallpaper` (default), `black`,
                                        `white` or #RRGGBB
    qt-gallery.py --self-test           check config load/reload, then exit

Style selection is the caller's: QT_STYLE_OVERRIDE=hyprnux, and
QT_PLUGIN_PATH to a prefix that holds the plugin.
"""

import argparse
import json
import os
import sys
from pathlib import Path

from PyQt6.QtCore import QEvent, QEventLoop, QObject, QSize, Qt, QTimer
from PyQt6.QtGui import (
    QAction,
    QActionGroup,
    QBrush,
    QColor,
    QImage,
    QLinearGradient,
    QPainter,
    QStandardItem,
    QStandardItemModel,
)
from PyQt6.QtWidgets import (
    QAbstractItemView,
    QApplication,
    QCheckBox,
    QComboBox,
    QDialogButtonBox,
    QDoubleSpinBox,
    QFormLayout,
    QFrame,
    QGridLayout,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QListView,
    QListWidget,
    QListWidgetItem,
    QMainWindow,
    QMenu,
    QProgressBar,
    QPushButton,
    QRadioButton,
    QScrollArea,
    QSlider,
    QSpinBox,
    QSplitter,
    QStyle,
    QTableView,
    QTabWidget,
    QTextEdit,
    QToolBar,
    QToolButton,
    QTreeView,
    QVBoxLayout,
    QWidget,
)

TITLE = "Hyprnux Gallery Qt"


def section(title: str) -> QLabel:
    label = QLabel(title)
    font = label.font()
    font.setBold(True)
    label.setFont(font)
    return label


def make_column(enabled: bool) -> tuple[QWidget, QVBoxLayout]:
    """One state column; every family is built once per column."""
    col = QWidget()
    lay = QVBoxLayout(col)
    lay.setContentsMargins(4, 4, 4, 4)
    lay.setSpacing(8)
    col.setEnabled(enabled)
    return col, lay


def fill_controls(lay: QVBoxLayout, enabled: bool, focus_target: list) -> None:
    style = QApplication.style()

    lay.addWidget(section("Buttons"))
    row = QHBoxLayout()
    default = QPushButton("Default")
    suggested = QPushButton("Suggested")
    suggested.setDefault(True)
    destructive = QPushButton("Destructive")
    destructive.setProperty("hyprnux-role", "destructive")
    row.addWidget(default)
    row.addWidget(suggested)
    row.addWidget(destructive)
    lay.addLayout(row)
    row = QHBoxLayout()
    checkable = QPushButton("Checked")
    checkable.setCheckable(True)
    checkable.setChecked(True)
    flat = QPushButton("Flat")
    flat.setFlat(True)
    small = QPushButton("Small")
    small.setProperty("hyprnux-size", "small")
    tool = QToolButton()
    tool.setText("Tool")
    tool.setIcon(style.standardIcon(QStyle.StandardPixmap.SP_DirOpenIcon))
    tool.setToolButtonStyle(Qt.ToolButtonStyle.ToolButtonTextBesideIcon)
    row.addWidget(checkable)
    row.addWidget(flat)
    row.addWidget(small)
    row.addWidget(tool)
    lay.addLayout(row)

    lay.addWidget(section("Check boxes, radios, switches"))
    row = QHBoxLayout()
    for text, state in (("Off", Qt.CheckState.Unchecked), ("On", Qt.CheckState.Checked),
                        ("Partial", Qt.CheckState.PartiallyChecked)):
        box = QCheckBox(text)
        box.setTristate(True)
        box.setCheckState(state)
        row.addWidget(box)
    lay.addLayout(row)
    row = QHBoxLayout()
    for text, on in (("Radio A", True), ("Radio B", False)):
        radio = QRadioButton(text)
        radio.setAutoExclusive(False)
        radio.setChecked(on)
        row.addWidget(radio)
    lay.addLayout(row)
    row = QHBoxLayout()
    for text, on in (("Switch off", False), ("Switch on", True)):
        switch = QCheckBox(text)
        switch.setProperty("hyprnux-switch", True)
        switch.setChecked(on)
        row.addWidget(switch)
    lay.addLayout(row)

    lay.addWidget(section("Text entries"))
    plain = QLineEdit("Line edit")
    placeholder = QLineEdit()
    placeholder.setPlaceholderText("Placeholder")
    search = QLineEdit("Search field")
    search.setClearButtonEnabled(True)
    lay.addWidget(plain)
    lay.addWidget(placeholder)
    lay.addWidget(search)
    if enabled:
        focused = QLineEdit("Focused")
        lay.addWidget(focused)
        focus_target.append(focused)

    lay.addWidget(section("Spin boxes, combo boxes"))
    row = QHBoxLayout()
    spin = QSpinBox()
    spin.setRange(0, 100)
    spin.setValue(42)
    dspin = QDoubleSpinBox()
    dspin.setValue(3.14)
    row.addWidget(spin)
    row.addWidget(dspin)
    lay.addLayout(row)
    row = QHBoxLayout()
    combo = QComboBox()
    combo.addItems(["Combo box", "Second", "Third"])
    editable = QComboBox()
    editable.setEditable(True)
    editable.addItems(["Editable", "Other"])
    row.addWidget(combo)
    row.addWidget(editable)
    lay.addLayout(row)

    lay.addWidget(section("Sliders, progress"))
    slider = QSlider(Qt.Orientation.Horizontal)
    slider.setValue(35)
    ticks = QSlider(Qt.Orientation.Horizontal)
    ticks.setTickPosition(QSlider.TickPosition.TicksBelow)
    ticks.setValue(70)
    lay.addWidget(slider)
    lay.addWidget(ticks)
    row = QHBoxLayout()
    vslider = QSlider(Qt.Orientation.Vertical)
    vslider.setValue(60)
    vslider.setFixedHeight(64)
    row.addWidget(vslider)
    bars = QVBoxLayout()
    for value in (0, 55, 100):
        bar = QProgressBar()
        bar.setValue(value)
        bars.addWidget(bar)
    busy = QProgressBar()
    busy.setRange(0, 0)
    bars.addWidget(busy)
    row.addLayout(bars)
    lay.addLayout(row)
    lay.addStretch(1)


def build_controls_page(focus_target: list) -> QWidget:
    page = QWidget()
    outer = QHBoxLayout(page)
    for title, enabled in (("Enabled", True), ("Disabled", False)):
        col, lay = make_column(enabled)
        header = QLabel(title)
        header.setEnabled(True)
        outer_col = QVBoxLayout()
        outer_col.addWidget(header)
        outer_col.addWidget(col, 1)
        holder = QWidget()
        holder.setLayout(outer_col)
        fill_controls(lay, enabled, focus_target)
        outer.addWidget(holder, 1)
    scroll = QScrollArea()
    scroll.setWidgetResizable(True)
    scroll.setWidget(page)
    return scroll


def build_views_page() -> QWidget:
    page = QWidget()
    lay = QGridLayout(page)

    tree = QTreeView()
    model = QStandardItemModel()
    model.setHorizontalHeaderLabels(["Name", "Kind", "Size"])
    for i, (name, kind) in enumerate((("Documents", "Folder"), ("Pictures", "Folder"), ("Music", "Folder"))):
        parent = QStandardItem(name)
        model.appendRow([parent, QStandardItem(kind), QStandardItem("")])
        for j in range(3):
            parent.appendRow([QStandardItem(f"{name} item {j + 1}"), QStandardItem("File"),
                              QStandardItem(f"{(i + 1) * (j + 3) * 12} KB")])
    tree.setModel(model)
    tree.expandAll()
    tree.setCurrentIndex(model.index(1, 0, model.index(0, 0)))
    tree.setAlternatingRowColors(False)

    table = QTableView()
    tmodel = QStandardItemModel(6, 3)
    tmodel.setHorizontalHeaderLabels(["Column", "Second", "Third"])
    for r in range(6):
        for c in range(3):
            tmodel.setItem(r, c, QStandardItem(f"Cell {r + 1}.{c + 1}"))
    table.setModel(tmodel)
    table.setAlternatingRowColors(True)
    table.selectRow(2)
    table.setSelectionBehavior(QAbstractItemView.SelectionBehavior.SelectRows)

    listview = QListView()
    lmodel = QStandardItemModel()
    style = QApplication.style()
    for i in range(8):
        item = QStandardItem(style.standardIcon(QStyle.StandardPixmap.SP_FileIcon), f"List item {i + 1}")
        item.setCheckable(i % 3 == 0)
        lmodel.appendRow(item)
    listview.setModel(lmodel)
    listview.setCurrentIndex(lmodel.index(1, 0))

    text = QTextEdit()
    text.setPlainText("Text edit\nThe viewport is a Regular card.\n" + "Lorem ipsum dolor sit amet. " * 6)

    lay.addWidget(section("Tree with header"), 0, 0)
    lay.addWidget(tree, 1, 0)
    lay.addWidget(section("Table, alternating rows"), 0, 1)
    lay.addWidget(table, 1, 1)
    lay.addWidget(section("List view"), 2, 0)
    lay.addWidget(listview, 3, 0)
    lay.addWidget(section("Text edit"), 2, 1)
    lay.addWidget(text, 3, 1)
    return page


def build_surfaces_page() -> QWidget:
    page = QWidget()
    lay = QVBoxLayout(page)

    group = QGroupBox("Group box")
    form = QFormLayout(group)
    form.addRow("Name", QLineEdit("Hyprnux"))
    form.addRow("Kind", QComboBox())
    form.addRow(QCheckBox("Enable the thing"))
    lay.addWidget(group)

    inner_tabs = QTabWidget()
    for name in ("Segment one", "Segment two", "Segment three"):
        inner = QWidget()
        QVBoxLayout(inner).addWidget(QLabel(f"{name} content"))
        inner_tabs.addTab(inner, name)
    lay.addWidget(inner_tabs)

    frame = QFrame()
    frame.setFrameShape(QFrame.Shape.StyledPanel)
    QVBoxLayout(frame).addWidget(QLabel("Styled panel frame"))
    lay.addWidget(frame)

    lay.addWidget(section("Dialog button box"))
    buttons = QDialogButtonBox(
        QDialogButtonBox.StandardButton.Ok | QDialogButtonBox.StandardButton.Apply
        | QDialogButtonBox.StandardButton.Cancel | QDialogButtonBox.StandardButton.Discard
    )
    buttons.button(QDialogButtonBox.StandardButton.Ok).setDefault(True)
    lay.addWidget(buttons)

    tip = QPushButton("Hover for a tooltip")
    tip.setToolTip("Tooltip: opaque, radius small")
    lay.addWidget(tip)
    lay.addStretch(1)
    return page


class Gallery(QMainWindow):
    def __init__(self) -> None:
        super().__init__()
        self.setWindowTitle(TITLE)
        self.resize(1100, 720)
        self.focus_target: list = []
        self.file_menu: QMenu
        self.tabs: QTabWidget

        self._build_menus()
        self._build_toolbar()

        splitter = QSplitter()
        sidebar = QListWidget()
        sidebar.setMaximumWidth(220)
        style = self.style()
        for text, icon in (("Controls", QStyle.StandardPixmap.SP_ComputerIcon),
                           ("Views", QStyle.StandardPixmap.SP_DirIcon),
                           ("Surfaces", QStyle.StandardPixmap.SP_DesktopIcon),
                           ("Settings", QStyle.StandardPixmap.SP_FileDialogDetailedView),
                           ("About", QStyle.StandardPixmap.SP_MessageBoxInformation)):
            sidebar.addItem(QListWidgetItem(style.standardIcon(icon), text))
        sidebar.setCurrentRow(1)

        tabs = self.tabs = QTabWidget()
        tabs.addTab(build_controls_page(self.focus_target), "Controls")
        tabs.addTab(build_views_page(), "Views")
        tabs.addTab(build_surfaces_page(), "Surfaces")
        splitter.addWidget(sidebar)
        splitter.addWidget(tabs)
        splitter.setStretchFactor(1, 1)
        self.setCentralWidget(splitter)
        self.statusBar().showMessage("Status bar")

    def _build_menus(self) -> None:
        bar = self.menuBar()
        self.file_menu = bar.addMenu("&File")
        self.file_menu.addAction("New").setShortcut("Ctrl+N")
        self.file_menu.addAction("Open...").setShortcut("Ctrl+O")
        recent = self.file_menu.addMenu("Recent")
        recent.addAction("first.txt")
        recent.addAction("second.txt")
        self.file_menu.addSeparator()
        disabled = self.file_menu.addAction("Disabled item")
        disabled.setEnabled(False)
        self.file_menu.addAction("Quit").triggered.connect(QApplication.quit)

        edit = bar.addMenu("&Edit")
        edit.addAction("Undo").setShortcut("Ctrl+Z")
        edit.addAction("Redo").setShortcut("Ctrl+Shift+Z")
        view = bar.addMenu("&View")
        for text, on in (("Show grid", True), ("Show rulers", False)):
            act = view.addAction(text)
            act.setCheckable(True)
            act.setChecked(on)
        view.addSeparator()
        group = QActionGroup(self)
        for text, on in (("Compact", False), ("Comfortable", True)):
            act = view.addAction(text)
            act.setCheckable(True)
            act.setChecked(on)
            group.addAction(act)
        bar.addMenu("&Help").addAction("About")

    def _build_toolbar(self) -> None:
        bar = QToolBar("Main")
        bar.setIconSize(QSize(16, 16))
        style = self.style()
        for text, icon in (("Open", QStyle.StandardPixmap.SP_DirOpenIcon),
                           ("Save", QStyle.StandardPixmap.SP_DialogSaveButton),
                           ("Reload", QStyle.StandardPixmap.SP_BrowserReload)):
            bar.addAction(style.standardIcon(icon), text)
        bar.addSeparator()
        toggle = QAction(style.standardIcon(QStyle.StandardPixmap.SP_FileDialogListView), "List", self)
        toggle.setCheckable(True)
        toggle.setChecked(True)
        bar.addAction(toggle)
        bar.addSeparator()
        bar.addWidget(QLineEdit("Toolbar entry"))
        self.addToolBar(bar)

    def focus_entry(self) -> None:
        if self.focus_target:
            self.activateWindow()
            self.focus_target[0].setFocus(Qt.FocusReason.TabFocusReason)


def backdrop_image(spec: str, size: QSize) -> QImage:
    img = QImage(size, QImage.Format.Format_ARGB32)
    if spec == "black":
        img.fill(QColor("#000000"))
    elif spec == "white":
        img.fill(QColor("#ffffff"))
    elif spec.startswith("#"):
        img.fill(QColor(spec))
    else:  # a wallpaper stand-in with enough color and edges to show the tint
        p = QPainter(img)
        grad = QLinearGradient(0, 0, size.width(), size.height())
        grad.setColorAt(0.0, QColor("#7c3aed"))
        grad.setColorAt(0.5, QColor("#0ea5e9"))
        grad.setColorAt(1.0, QColor("#f97316"))
        p.fillRect(img.rect(), QBrush(grad))
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor(255, 255, 255, 90))
        for i in range(6):
            p.drawEllipse(60 + i * 170, 80 + (i % 3) * 200, 180, 180)
        p.end()
    return img


def save_grab(widget: QWidget, path: str, backdrop: str) -> None:
    pixmap = widget.grab()
    img = backdrop_image(backdrop, pixmap.size())
    p = QPainter(img)
    p.drawPixmap(0, 0, pixmap)
    p.end()
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    img.save(path)
    print(f"grab: {path} ({pixmap.width()}x{pixmap.height()}, translucent="
          f"{widget.testAttribute(Qt.WidgetAttribute.WA_TranslucentBackground)})")


class PaletteWatcher(QObject):
    """Re-evaluates a predicate on every application palette change (event
    driven) and quits the nested loop once it holds."""

    def __init__(self, loop: QEventLoop, predicate) -> None:
        super().__init__()
        self.loop = loop
        self.predicate = predicate
        self.hit = False

    def eventFilter(self, obj, event):  # noqa: N802
        if event.type() == QEvent.Type.ApplicationPaletteChange and self.predicate():
            self.hit = True
            self.loop.quit()
        return False


def wait_until(app: QApplication, action, predicate, timeout_ms: int = 3000) -> bool:
    """Run `action`, then spin the event loop until `predicate()` holds after a
    palette change. The timer is only the safety net for "must not change" cases."""
    loop = QEventLoop()
    watcher = PaletteWatcher(loop, predicate)
    app.installEventFilter(watcher)
    QTimer.singleShot(0, action)
    QTimer.singleShot(timeout_ms, loop.quit)
    loop.exec()
    app.removeEventFilter(watcher)
    return watcher.hit or predicate()


def write_config(path: Path, data: dict) -> None:
    """Atomic write, like the runtime generator does."""
    # hyprnux-inputs: -- path.parent is the folder of the file it writes, not a read
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(data))
    os.replace(tmp, path)


def self_test(app: QApplication) -> int:
    state = os.environ.get("XDG_STATE_HOME")
    if not state or "XDG_STATE_HOME" not in os.environ:
        print("self-test needs a sandbox XDG_STATE_HOME", file=sys.stderr)
        return 2
    cfg = Path(state) / "hyprnux" / "qt-style.json"
    failures: list[str] = []

    def check(name: str, ok: bool, detail: str = "") -> None:
        print(f"{'ok  ' if ok else 'FAIL'} {name}{(' - ' + detail) if detail else ''}")
        if not ok:
            failures.append(name)

    def pal() -> dict:
        p = QApplication.palette()
        return {
            "window": p.window().color().name(QColor.NameFormat.HexArgb),
            "highlight": p.highlight().color().name(QColor.NameFormat.HexArgb),
            "text": p.windowText().color().name(QColor.NameFormat.HexArgb),
        }

    check("style is hyprnux", QApplication.style().objectName().lower() != "" and
          QApplication.style().metaObject().className().endswith("HyprnuxStyle"),
          QApplication.style().metaObject().className())
    first = pal()
    print("initial palette", first)
    check("window carries glass alpha", QColor(first["window"]).alpha() < 255, first["window"])
    check("highlight is accent at 30%", QColor(first["highlight"]).alpha() < 255, first["highlight"])

    win = Gallery()
    win.show()
    app.processEvents()
    check("top-level is translucent", win.testAttribute(Qt.WidgetAttribute.WA_TranslucentBackground))

    # 1. pin the other mode through the file (watcher, atomic rename)
    dark = first["text"].lower() == "#fff5f5fa"
    other = "light" if dark else "dark"
    hit = wait_until(app, lambda: write_config(cfg, {"version": 1, "mode": other}), lambda: pal() != first)
    second = pal()
    check(f"file pins mode={other}", hit, f"{second}")

    # 2. a second atomic rename must still be seen (watch re-added)
    hit = wait_until(app, lambda: write_config(
        cfg, {"version": 1, "mode": other, "colors": {other: {"accent": "#FF0000FF"}}}),
        lambda: pal()["highlight"].lower() == "#4dff0000")
    check("second write is seen", hit, pal()["highlight"])

    # 3. invalid JSON keeps the last good values (nothing may change)
    before = pal()
    cfg.write_text("{ not json")
    wait_until(app, lambda: None, lambda: pal() != before, 500)
    check("invalid JSON keeps last good values", pal() == before)

    # 4. recovery
    hit = wait_until(app, lambda: write_config(cfg, {"version": 1, "mode": other}), lambda: pal() == second)
    check("recovers after invalid JSON", hit, str(pal()))

    # 5. glass off flattens the application Window color
    hit = wait_until(app, lambda: write_config(cfg, {"version": 1, "mode": other, "glass": False}),
                     lambda: QColor(pal()["window"]).alpha() == 255)
    check("glass:false makes Window opaque", hit, pal()["window"])
    check("an already-translucent window keeps its tint",
          QColor(win.palette().window().color().name(QColor.NameFormat.HexArgb)).alpha() < 255)

    # 6. glass back on; colorSchemeChanged cannot be exercised offscreen (the
    # offscreen platform theme ignores requestColorScheme), only the wiring.
    hit = wait_until(app, lambda: write_config(cfg, {"version": 1, "mode": None}),
                     lambda: QColor(pal()["window"]).alpha() < 255)
    check("mode:null + glass:true restores the tint", hit, pal()["window"])
    print("skip colorSchemeChanged (not observable offscreen; bench step)")

    cfg.unlink(missing_ok=True)
    print("FAILED" if failures else "all checks passed")
    return 1 if failures else 0


def main() -> int:
    ap = argparse.ArgumentParser(description=TITLE)
    ap.add_argument("--open-menu", action="store_true")
    ap.add_argument("--quit-after", type=float, default=0, metavar="N")
    ap.add_argument("--grab", metavar="PNG")
    ap.add_argument("--backdrop", default="wallpaper")
    ap.add_argument("--self-test", action="store_true")
    args, qt_args = ap.parse_known_args()

    app = QApplication([sys.argv[0], *qt_args])
    app.setApplicationName("hyprnux-gallery-qt")
    app.setDesktopFileName("hyprnux-gallery-qt")

    if args.self_test:
        return self_test(app)

    win = Gallery()
    win.show()
    QTimer.singleShot(0, win.focus_entry)

    if args.open_menu:
        def pop() -> None:
            pos = win.menuBar().mapToGlobal(win.menuBar().actionGeometry(win.file_menu.menuAction()).bottomLeft())
            win.file_menu.popup(pos)
        QTimer.singleShot(200, pop)

    if args.grab:
        def grab() -> None:
            app.processEvents()
            stem = Path(args.grab)
            save_grab(win, args.grab, args.backdrop)
            if args.open_menu:
                save_grab(win.file_menu, str(stem.with_name(stem.stem + "-menu.png")), args.backdrop)
            for index, name in ((1, "views"), (2, "surfaces")):
                win.tabs.setCurrentIndex(index)
                app.processEvents()
                save_grab(win, str(stem.with_name(f"{stem.stem}-{name}.png")), args.backdrop)
            app.quit()
        QTimer.singleShot(600, grab)
    elif args.quit_after > 0:
        QTimer.singleShot(int(args.quit_after * 1000), app.quit)

    return app.exec()


if __name__ == "__main__":
    sys.exit(main())
