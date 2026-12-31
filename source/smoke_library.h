// Exercise actual component hit tests, filtered lists, target switching and loading.
{
    MemoryBlock original;
    p.getStateInformation(original);
    auto &lib = ui.libraryView;
    using L = Face::Library;
    auto point = [&](Point<float> pt, int clicks = 1) {
        return MouseEvent(Desktop::getInstance().getMainMouseSource(), pt, ModifierKeys::leftButtonModifier,
                          1.f, 0, 0, 0, 0, &lib, &lib, Time(), pt, Time(), clicks, false);
    };
    auto press = [&](Rectangle<float> r, int clicks = 1) {
        auto e = point(r.getCentre(), clicks);
        lib.mouseDown(e);
        lib.mouseUp(e);
    };
    auto query = [&](String q) {
        lib.search.setText(q, false);
        lib.filter();
    };
    auto restore = [&] {
        p.setStateInformation(original.getData(), (int)original.getSize());
        return waitEdit();
    };
    const auto preset = ui.toolbar(Face::presetButton);
    for (int i = 0; i < (int)std::size(Face::toolbarNames); ++i)
        if (ui.toolbarAt(ui.toolbar(i).getCentre().translated(0, -52)) != i)
            return 882;
    click(preset.getRight() - 19, preset.getCentreY() - 52);
    if (!lib.isVisible() || lib.page != L::artists)
        return 218;
    if (p.hasInit()) {
        press(L::row(true, 2));
        snapshot("Library-preview");
        press(L::row(true, 0));
        query("bryn arp city");
        if (lib.hits.size() != 1 || lib.items[lib.hits[0]].name != "Arp City BB")
            return 219;
        press(L::row(false, 0), 2);
        if (lib.isVisible() || !waitEdit() || p.currentPreset() != "Arp City BB" || !restore())
            return 220;
        selectView(Face::presetButton);
    }
    query("no-such-sound-87654321");
    lib.search.keyPressed(KeyPress(KeyPress::returnKey));
    if (!lib.isVisible() || lib.choice != -1)
        return 221;
    press(L::tab(L::banks));
    query("H:88");
    if (lib.hits.size() != 1 || lib.items[lib.hits[0]].name != "Smoke Test")
        return 222;
    press(L::loadBox());
    if (!waitEdit() || ui.bankSlot != 511 || !restore())
        return 223;
    ui.pickSound(4);
    press(L::row(false, 5));
    lib.search.keyPressed(KeyPress(KeyPress::returnKey));
    if (!waitEdit() || ui.orgLayer != 1 || ui.barRead(8) != 8 || !restore())
        return 224;
    selectView(1);
    ui.pickSound(0);
    // A detached editor needs its visibility flag for JUCE child hit testing.
    editor->setVisible(true);
    for (int w : {840, 1200, 2400}) {
        editor->setSize(w, roundToInt(.56 * w));
        auto coord = L::loadBox().getCentre().transformedBy(lib.getTransform());
        if (w == 840)
            snapshot("Library-small-preview");
        if (editor->getComponentAt(coord.roundToInt()) != &lib ||
            !editor->createComponentSnapshot(editor->getLocalBounds(), true).isValid())
            return 225;
    }
    editor->setVisible(false);
    editor->setSize(1200, 672);
    if (p.hasInit()) {
        query("White Grand");
        snapshot("Piano-library-preview");
        query("P0006");
        press(L::option(1));
        if (lib.target != 1 || lib.hits.size() != 1)
            return 226;
        press(L::loadBox());
        if (!waitEdit() || !ui.pianoFile(1).getFileName().contains("P0006") || !restore())
            return 227;
        ui.pickSound(2);
        query("symphstr");
        snapshot("Sample-library-preview");
        query({});
        if (lib.count(1) <= L::rows)
            return 228;
        auto e = point(lib.track(1).getBottomLeft().translated(3.f, -2.f));
        lib.mouseDown(e);
        lib.mouseUp(e);
        if (lib.start[1] != lib.limit(1))
            return 229;
        query("S0596");
        press(L::option(2));
        lib.search.keyPressed(KeyPress(KeyPress::returnKey));
        if (!waitEdit() || !ui.pianoFile(6).getFileName().contains("S0596") || !restore())
            return 230;
    } else if (lib.count(1) || !lib.isVisible())
        return 231;
    ui.pickSound(5);
    if (!restore())
        return 232;
    ui.timerCallback();
    if (lib.isVisible())
        return 233;
    selectView(Face::presetButton);
    p.panic = false;
    press(ui.toolbar(2));
    if (!p.panic.exchange(false) || !lib.isVisible())
        return 647;
    press(L::tab(L::user));
    lib.search.keyPressed(KeyPress(KeyPress::downKey));
    if (lib.page != L::user || lib.choice != 1)
        return 234;
    lib.search.keyPressed(KeyPress(KeyPress::escapeKey));
    if (lib.isVisible())
        return 235;
    selectView(0);
    std::cout << "PASS: custom library, search, keyboard, layer targets, scaled hit regions and stale loads"
              << std::endl;
}
