{
    MemoryBlock before;
    p.getStateInformation(before);
    selectView(Face::studioButton);
    auto press = [&](float x, float y) {
        click(x, y);
        return waitEdit();
    };
    if (!press(22, 288) || ui.focused != 2 || !press(912, 18))
        return 801;
    auto flip = [&](float x, float y, int bit) {
        int old = ui.editRead(bit, 1);
        return press(x, y) && old != ui.editRead(bit, 1);
    };
    int voice = ui.synVoice(), perf = ui.synPerf();
    click(925, 60);
    if (!flip(927, 236, voice + 115) || !flip(1100, 236, voice + 116))
        return 802;
    click(1025, 60);
    if (!flip(985, 236, voice + 331))
        return 803;
    click(1130, 60);
    int velocity = ui.synV(208, 2);
    if (!press(980, 236) || ui.synV(208, 2) != (velocity + 1) % 4)
        return 804;
    click(590, 60);
    if (!flip(589, 236, 2852) || !flip(589, 236, 2852) || !flip(700, 236, 2855) ||
        !flip(785, 236, perf + 126))
        return 805;
    click(650, 60);
    if (!flip(589, 236, 2854) || !flip(589, 236, 2854))
        return 806;
    click(736, 60);
    if (!flip(589, 236, 2853) || !flip(700, 236, perf + 131))
        return 807;
    click(795, 236);
    if (ui.stPage != Face::stArpEdit || !flip(250, 315, perf + 130) || !flip(755, 315, perf + 165))
        return 808;
    int length = ui.synLength();
    if (!press(length == 16 ? 560 : 693, 314) || ui.synLength() == length || !press(496, 316))
        return 809;
    for (int j = 0; j < 3; ++j) {
        int b = ui.synCell(j + 2, 0), v = ui.synP(b, 2);
        if (!press(321, 371.f + 28 * j) || ui.synP(b, 2) == v ||
            ui.editRead(perf + 408 + b, 2) != ui.synP(b, 2))
            return 810;
    }
    snapshot("Studio-pattern");
    click(412, 20);
    if (ui.stPage != Face::stLayerEdit || !press(1162, 348) || ui.editRead(2759, 7) != 6 ||
        !press(1162, 384) || !ui.synP(58))
        return 811;
    snapshot("Studio-layer");
    click(268, 419);
    if (!ui.sectionEdit || !press(268, 419) || ui.sectionEdit)
        return 812;
    click(605, 347);
    click(68, 349);
    if (ui.focused != 5 || !press(765, 347) || ui.editRead(2790, 7) != 6)
        return 813;
    if (!press(752, 472) || ui.editRead(2790, 7) == 6)
        return 814;
    click(40, 20);
    bool scenePedal = ui.edit.scenePedal, pedalTap = ui.edit.pedalTap;
    if (ui.stPage != Face::stProgramEdit || !press(572, 348) || scenePedal == ui.edit.scenePedal ||
        !press(445, 383) || pedalTap == ui.edit.pedalTap || !press(826, 418) || ui.transposeAmount() != 1)
        return 815;
    snapshot("Studio-program");
    if (!editor->keyPressed(KeyPress(KeyPress::escapeKey)) || ui.stPage != Face::stEffects)
        return 818;
    // JUCE sends mouseDoubleClick after mouseUp for every click from the second onward.
    int64 morphTime = 1000;
    auto morphClick = [&](int src, int count, int expected, int gapMs = 50) {
        const Time when(morphTime += gapMs);
        auto pos = mouse(146.f + 200 * src, 474).position;
        MouseEvent e(Desktop::getInstance().getMainMouseSource(), pos, ModifierKeys::leftButtonModifier,
                     1.f, 0, 0, 0, 0, editor.get(), editor.get(), when, pos, when, count, false);
        editor->mouseDown(e);
        editor->mouseUp(e);
        if (count >= 2)
            editor->mouseDoubleClick(e);
        return ui.assignMorph == expected && ui.lockedSource == expected && ui.editEndpoint(183) == (expected >= 0);
    };
    for (int src = 0; src < 3; ++src) {
        if (!morphClick(src, 1, src) || !morphClick(src, 2, -1) || !morphClick(src, 3, -1, 119) ||
            !morphClick(src, 4, src, 1) || !morphClick(src, 1, -1, 500) || !morphClick(src, 2, -1) ||
            !morphClick(src, 3, src, 100) || !morphClick(src, 4, -1))
            return 832;
    }
    if (!morphClick(0, 2, 0) || !morphClick(1, 1, 1) || !morphClick(2, 1, 2) || !morphClick(2, 2, -1))
        return 833;
    std::cout << "PASS: Studio rapid Morph exit, repeated clicks and source switching" << std::endl;
    auto morphMenu = [&](int src, bool track = false) {
        auto pos = mouse((track ? 240.f : 146.f) + 200 * src, 474).position;
        MouseEvent right(Desktop::getInstance().getMainMouseSource(), pos, ModifierKeys::rightButtonModifier,
                         1.f, 0, 0, 0, 0, editor.get(), editor.get(), Time(), pos, Time(), 1, false);
        editor->mouseDown(right);
        editor->mouseUp(right);
        return ui.contextId == 131 + src && ui.stPage == Face::stEffects;
    };
    auto pickRow = [&](int row) {
        auto pos = ui.contextRow(row).getCentre();
        return press(pos.x, pos.y) && !ui.contextId;
    };
    click(146, 474);
    ui.setEndpoint(183, ui.menuValue(183) > 63 ? 17 : 105);
    if (!waitEdit())
        return 816;
    click(146, 474);
    if (!morphMenu(0) || !pickRow(6) || ui.copiedMorph.source != 0 || !morphMenu(1, true))
        return 817;
    snapshot("Studio-morph-menu");
    if (!pickRow(7) || !ui.hasMorphSource(1) || !morphMenu(2) || !pickRow(7) ||
        !ui.hasMorphSource(2) || !morphMenu(2) || !pickRow(8) || ui.hasMorphSource(2) ||
        !ui.hasMorphSource(1) || !press(752, 472) || !ui.hasMorphSource(2))
        return 831;
    click(70, 58);
    if (!flip(1124, 22, 510) || !flip(1000, 22, 512))
        return 819;
    click(922, 22);
    if (ui.flashMid != "Synced")
        return 820;
    selectView(1);
    ui.focusLayer(2);
    auto &display = ui.panelDisplay;
    ui.flashTop.clear();
    const int oldScroll = p.scroll;
    p.scroll = 5500;
    auto shiftLayer = [&](int id, bool hold) {
        auto q = Point<float>(ui.centres[id][0], ui.centres[id][1]).transformedBy(ui.projection());
        auto pos = mouse(q.x, q.y).position;
        MouseEvent down(Desktop::getInstance().getMainMouseSource(), pos,
                        ModifierKeys::shiftModifier | ModifierKeys::leftButtonModifier, 1.f,
                        0, 0, 0, 0, editor.get(), editor.get(), Time(), pos, Time(), 1, false);
        editor->mouseDown(down);
        if (hold)
            ui.downTime -= 600;
        editor->mouseUp(down);
    };
    auto choose = [&](int i) { display.choose(display.at(display.cell(i).getCentre())); };
    shiftLayer(165, false);
    if (!display.isVisible() || display.count() != 21)
        return 821;
    snapshot("Panel-pan");
    // JUCE skips invisible roots during getComponentAt, even in the offscreen harness.
    const bool wasVisible = editor->isVisible();
    editor->setVisible(true);
    for (int w : {840, 1500, 1200}) {
        editor->setSize(w, Face::windowHeight(w));
        auto pos = display.cell(3).getCentre();
        auto e = mouse(pos.x, pos.y);
        auto local = e.getEventRelativeTo(&display);
        if (editor->getComponentAt(e.getPosition()) != &display || display.at(local.position) != 3)
            return 830;
        if (w == 1200)
            display.mouseDown(local);
    }
    editor->setVisible(wasVisible);
    if (!waitEdit() || display.isVisible() || ui.editRead(2759, 7) != (-42 & 127))
        return 822;
    shiftLayer(163, true);
    if (!display.isVisible() || display.count() != 9)
        return 823;
    snapshot("Panel-bend");
    choose(8);
    if (!waitEdit() || ui.synP(59, 4) != 8 || !ui.synP(58))
        return 824;
    p.scroll = oldScroll;
    ui.splitMenu();
    choose(0);
    if (!display.isVisible() || display.count() != 16 || display.items()[12].enabled)
        return 825;
    snapshot("Panel-split");
    display.choose(-4);
    if (display.count() != 3)
        return 826;
    display.close();
    ui.midiMenu();
    choose(0);
    if (display.count() != 18 || display.frame().getBottom() > 620)
        return 827;
    display.close();
    ui.externMenu();
    choose(1);
    choose(2);
    choose(1);
    if (display.count() != 16)
        return 828;
    display.close();
    ui.storeAsDialog();
    snapshot("Panel-store");
    display.close();
    ui.shifted = false;
    ui.studioEnv = 2;
    ui.studioSynth = 0;
    ui.copiedMorph = {};
    ui.layerClipboard = {};
    p.setStateInformation(before.getData(), (int)before.getSize());
    if (!waitEdit())
        return 829;
    ui.timerCallback();
    std::cout << "PASS: Studio secondary controls, linked pattern steps, layer paste/undo, program and Morph"
              << std::endl;
    std::cout << "PASS: Panel pan, pitch range, split, MIDI, Extern and store displays" << std::endl;
}
