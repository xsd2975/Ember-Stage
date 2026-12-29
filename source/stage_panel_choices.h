// Menus live inside the editor, in the same 1200 x 620 coordinates as the panel.
struct PanelChoices {
    enum Style { list, pan, bend, store };
    struct Entry {
        String title;
        int id = 0;
        bool enabled = true, ticked = false;
        std::vector<Entry> children;
    };
    String title;
    Style style = list;
    std::vector<Entry> entries;
    void addItem(int id, String name, bool enabled = true, bool ticked = false) {
        entries.push_back({name, id, enabled, ticked});
    }
    void addSectionHeader(String name) {
        if (entries.empty())
            title = name;
        else
            addItem(0, name, false);
    }
    void addSubMenu(String name, PanelChoices &sub, bool ticked = false) {
        entries.push_back({name, 0, true, ticked, std::move(sub.entries)});
    }
};
struct PanelDisplay : Component {
    using Box = Rectangle<float>;
    using Entry = PanelChoices::Entry;
    Face &face;
    PanelChoices menu;
    std::function<void(int)> accept;
    TextEditor name;
    std::vector<int> path;
    int gen = -1, ownerView = -1, cursor = -1, category = 0;
    Point<float> anchor;
    explicit PanelDisplay(Face &owner) : face(owner) {
        setWantsKeyboardFocus(true);
        addChildComponent(name);
        name.setPopupMenuEnabled(false);
        name.setInputRestrictions(32);
        name.setScrollbarsShown(false);
        name.setFont(FontOptions("Bahnschrift", 18, Font::plain));
        name.setColour(TextEditor::backgroundColourId, Colour(0xff14282e));
        name.setColour(TextEditor::textColourId, Colour(0xffe4f6fc));
        name.setColour(TextEditor::highlightColourId, Colour(0xff467383));
        name.setColour(TextEditor::outlineColourId, Colours::transparentBlack);
        name.setColour(TextEditor::focusedOutlineColourId, Colour(0xff9ccedd));
        name.setColour(CaretComponent::caretColourId, Colour(0xffe4f6fc));
        name.onEscapeKey = [this] { close(); };
        name.onReturnKey = [this] { choose(-3); };
    }
    bool valid() const {
        return face.p.programReady() && gen == face.p.generation && ownerView == face.view;
    }
    void close() {
        setVisible(false);
        accept = {};
        path.clear();
        menu = {};
    }
    const std::vector<Entry> &items() const {
        auto *list = &menu.entries;
        for (int i : path)
            list = &(*list)[i].children;
        return *list;
    }
    int count() const { return (int)items().size(); }
    bool storing() const { return menu.style == PanelChoices::store; }
    bool strip() const { return menu.style == PanelChoices::pan || menu.style == PanelChoices::bend; }
    void resetCursor() {
        cursor = -1;
        for (int i = 0; i < count(); ++i)
            if (items()[i].enabled && (cursor < 0 || items()[i].ticked))
                cursor = i;
    }
    void open(PanelChoices choices, std::function<void(int)> action) {
        gen = face.generation;
        ownerView = face.view;
        menu = std::move(choices);
        accept = std::move(action);
        path.clear();
        anchor = {face.downX, face.downY};
        resetCursor();
        name.setVisible(storing());
        if (storing()) {
            category = 0;
            name.setBounds(nameBox().toNearestInt());
            name.setText(face.p.captureProgram().name, false);
            name.selectAll();
        }
        setVisible(true);
        toFront(false);
        if (isShowing()) {
            if (storing())
                name.grabKeyboardFocus();
            else
                grabKeyboardFocus();
        }
        repaint();
    }
    Box frame() const {
        if (storing())
            return {352, 154, 496, 312};
        float w = strip() ? 498.f : 310.f;
        float h = strip() ? 110.f : 54.f + 29 * count();
        float y = anchor.y + 16;
        if (y + h > 610)
            y = anchor.y - h - 16;
        return {jlimit(10.f, 1190.f - w, anchor.x - w * .5f), jlimit(10.f, jmax(10.f, 610.f - h), y), w, h};
    }
    Box nameBox() const { return frame().reduced(16, 0).withTrimmedTop(54).withHeight(34); }
    Box confirmBox() const { return frame().reduced(16, 0).withTrimmedTop(260).withHeight(36); }
    Box cell(int i) const {
        auto b = frame().reduced(12, 0);
        if (storing())
            return Face::stCell(b.withTrimmedTop(112.f + 34 * (i / 4)).withHeight(30), i % 4, 4, 4);
        if (strip())
            return Face::stCell(b.withTrimmedTop(46).withHeight(52), i, count(), 0);
        return b.withTrimmedTop(43.f + 29 * i).withHeight(28);
    }
    int at(Point<float> a) const {
        auto box = frame();
        if (!box.contains(a) || box.withHeight(38).removeFromRight(42).contains(a))
            return -2;
        if (!path.empty() && box.withHeight(38).removeFromLeft(58).contains(a))
            return -4;
        if (storing() && confirmBox().contains(a))
            return -3;
        for (int i = 0; i < count(); ++i)
            if (items()[i].enabled && cell(i).contains(a))
                return i;
        return -1;
    }
    void choose(int i) {
        face.syncEditor();
        if (!isVisible() || !valid() || i == -2)
            return close();
        if (i == -4 && !path.empty()) {
            cursor = path.back();
            path.pop_back();
            return repaint();
        }
        if (i == -3 && storing()) {
            auto title = name.getText().trim();
            if (title.isEmpty()) {
                if (isShowing())
                    name.grabKeyboardFocus();
                return;
            }
            auto group = items()[category].title;
            close();
            face.beginBankMode(BankMode::store);
            face.storeName = title;
            face.storeCategory = group;
            return;
        }
        if (i < 0 || i >= count() || !items()[i].enabled)
            return;
        if (storing()) {
            category = cursor = i;
            return repaint();
        }
        if (!items()[i].children.empty()) {
            path.push_back(i);
            resetCursor();
            return repaint();
        }
        int id = items()[i].id;
        auto action = std::move(accept);
        close();
        if (action && id) {
            face.recorded = false;
            action(id);
            face.commitPatch();
        }
    }
    void mouseDown(const MouseEvent &e) override { choose(e.mods.isPopupMenu() ? -2 : at(e.position)); }
    void mouseMove(const MouseEvent &e) override {
        int i = at(e.position);
        if (i >= 0 && i != cursor) {
            cursor = i;
            repaint();
        }
        setMouseCursor(i == -1 ? MouseCursor::NormalCursor : MouseCursor::PointingHandCursor);
    }
    void advance(int delta) {
        for (int j = 0; j < count(); ++j) {
            int i = jlimit(0, count() - 1, cursor + delta * (j + 1));
            if (items()[i].enabled) {
                cursor = i;
                break;
            }
        }
        repaint();
    }
    void mouseWheelMove(const MouseEvent &, const MouseWheelDetails &w) override {
        if (w.deltaY)
            advance(w.deltaY > 0 ? -1 : 1);
    }
    bool keyPressed(const KeyPress &key) override {
        if (key == KeyPress::escapeKey)
            choose(-2);
        else if (key == KeyPress::returnKey)
            choose(storing() ? -3 : cursor);
        else if (key == KeyPress::leftKey && !path.empty())
            choose(-4);
        else if (key == KeyPress::rightKey && cursor >= 0 && !items()[cursor].children.empty())
            choose(cursor);
        else if (key == KeyPress::downKey || key == KeyPress::rightKey)
            advance(1);
        else if (key == KeyPress::upKey || key == KeyPress::leftKey)
            advance(-1);
        else
            return false;
        return true;
    }
    void paint(Graphics &g) override {
        constexpr uint32 ink = 0xff071115, lcd = 0xffc4eafb, muted = 0xff91b1bc, lit = 0xff81d6bb;
        auto box = frame();
        Face::stFill(g, box.expanded(5).translated(0, 4), 0x60000000, 8);
        Face::stFill(g, box.expanded(1), 0xff536269, 5);
        Face::stFill(g, box, ink, 4);
        auto bar = box.withHeight(38);
        Face::stFill(g, bar, lcd, 3);
        Face::stTextAt(g, bar.removeFromRight(42), "x", 20, ink);
        auto title = menu.title;
        auto *list = &menu.entries;
        for (int i : path) {
            title = (*list)[i].title;
            list = &(*list)[i].children;
        }
        if (!path.empty())
            Face::stTextAt(g, bar.removeFromLeft(58), "< Back", 14, ink);
        if (strip() && cursor >= 0)
            Face::stTextAt(g, bar.removeFromRight(88), items()[cursor].title, 17, ink, Justification::centred, true);
        Face::stTextAt(g, bar.reduced(14, 0), title.toUpperCase(), 15, ink, Justification::centredLeft, true);
        for (int i = 0; i < count(); ++i) {
            const auto &e = items()[i];
            auto b = cell(i);
            bool hot = cursor == i, on = storing() ? category == i : e.ticked;
            if (menu.style == PanelChoices::pan) {
                if (hot)
                    Face::stFill(g, b.reduced(1, 0), 0xff22424d, 2);
                float h = on ? 24.f : i % 5 == 0 ? 17.f : 9.f;
                Face::stFill(g, {b.getCentreX() - 1.5f, b.getY() + 25 - h, 3, h}, on ? lit : hot ? lcd : muted);
                if (i % 5 == 0)
                    Face::stTextAt(g, b.withTrimmedTop(28).expanded(6, 0),
                                   i == 0 ? "L10" : i == 20 ? "R10" : i == 10 ? "C" : "5", 14, lcd);
                continue;
            }
            if (on || hot)
                Face::stFill(g, b.reduced(1, 0), on ? lit : 0xff22424d, 2);
            auto colour = !e.enabled ? (e.id ? 0xff51616a : lit) : on ? ink : hot ? lcd : muted;
            if (!e.children.empty())
                Face::stTextAt(g, b.removeFromRight(20), ">", 16, colour);
            Face::stTextAt(g, b.reduced(strip() ? 2.f : 9.f, 0), e.title, 15, colour,
                           strip() || storing() ? Justification::centred : Justification::centredLeft, on);
        }
        if (storing()) {
            Face::stFill(g, confirmBox(), lit, 2);
            Face::stTextAt(g, confirmBox(), "Choose slot", 16, ink, Justification::centred, true);
        }
    }
};
PanelDisplay panelDisplay{*this};
template <class Action> void panelMenu(PanelChoices &menu, Action action) {
    panelDisplay.open(std::move(menu), std::move(action));
}
