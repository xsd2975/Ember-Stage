{
    MemoryBlock original, stored;
    p.getStateInformation(original);
    selectView(Face::studioButton);
    if (ui.view != Face::studioView || p.view != Face::studioView)
        return 601;
    ui.syncEditor();
    click(76, 172);
    snapshot("Studio-piano");
    const auto touchName = [&] { return ui.studioCaption(Face::SK::dial, 241, "Touch"); };
    if (touchName() != "Touch" || !ui.studioRateControl(206))
        return 647;
    auto knob = mouse(926, 110);
    editor->mouseMove(knob);
    if (touchName() != ui.studioReadout(241, ui.menuValue(241)))
        return 648;
    snapshot("Studio-hover");
    editor->mouseDown(knob);
    editor->mouseExit(knob);
    if (touchName() == "Touch")
        return 649;
    editor->mouseUp(mouse(200, 20));
    if (touchName() != "Touch")
        return 650;
    p.panic = false;
    selectView(2);
    if (!p.panic.exchange(false) || ui.libraryView.isVisible() || ui.view != Face::studioView)
        return 633;
    click(287, 126);
    if (!ui.libraryView.isVisible() || ui.libraryView.page != Face::Library::pianos)
        return 602;
    ui.libraryView.close();
    auto previous = ui.editRead(ui.layerBits[0] + 55, 2);
    click(699, 131);
    if (!waitEdit() || ui.editRead(ui.layerBits[0] + 55, 2) != (previous + 1) % 3)
        return 603;
    int level = p.level(0).load();
    auto fader = mouse(85, 197);
    editor->mouseDown(fader);
    editor->mouseDrag(mouse(90, 197));
    editor->mouseDrag(mouse(60, 197));
    editor->mouseUp(fader);
    int changed = p.level(0).load();
    if (changed == level || ui.canRedo())
        return 634;
    click(752, 472);
    if (!waitEdit() || p.level(0) != level || !ui.canRedo())
        return 635;
    click(752, 472);
    if (!waitEdit() || ui.editRead(ui.layerBits[0] + 55, 2) != previous)
        return 636;
    selectView(1);
    click(1150, 26);
    if (!waitEdit() || ui.editRead(ui.layerBits[0] + 55, 2) != (previous + 1) % 3)
        return 637;
    selectView(Face::studioButton);
    click(824, 472);
    if (!waitEdit() || p.level(0) != changed || ui.canRedo())
        return 638;
    click(752, 472);
    if (!waitEdit() || p.level(0) != level || !ui.canRedo())
        return 639;
    click(24, 55);
    if (ui.canRedo())
        return 640;
    if (!waitEdit() || ui.focused != 3 || !(p.layers[0] & 8))
        return 604;
    click(250, 173);
    if (!waitEdit() || p.bars[0] != 4)
        return 605;
    click(752, 472);
    if (!waitEdit() || p.bars[0] == 4)
        return 641;
    click(824, 472);
    if (!waitEdit() || p.bars[0] != 4)
        return 642;
    editor->mouseExit(mouse(0, 0));
    snapshot("Studio-organ");
    for (int model = 1; model <= 6; ++model) {
        ui.studioPick(110, model % 6, true);
        if (!waitEdit() || ui.editRead(ui.layerBits[3] + 9, 3) != model % 6)
            return 701;
        if (model <= 3)
            snapshot("Studio-organ-" + String(model));
    }
    click(22, 288);
    if (!waitEdit() || ui.focused != 2 || !(p.layers[0] & 4))
        return 606;
    click(912, 18);
    if (!waitEdit() || !ui.synP(0))
        return 607;
    click(360, 196);
    if (!waitEdit() || ui.synP(69, 2) != 1 || !ui.synP(70))
        return 673;
    click(470, 196);
    if (!waitEdit() || ui.synP(69, 2) != 2 || !ui.synP(69))
        return 674;
    int priority = ui.synP(71, 2);
    click(300, 226);
    if (!waitEdit() || ui.synP(71, 2) != (priority + 1) % 3)
        return 675;
    {
        const int oldScroll = p.scroll;
        selectView(1);
        p.scroll = 5500;
        auto q = Point<float>(ui.centres[197][0], ui.centres[197][1]).transformedBy(ui.projection());
        if (ui.mappedId(q) != 197 || ui.mappedId(q, true) != 290)
            return 689;
        auto pos = mouse(q.x, q.y).position;
        MouseEvent down(Desktop::getInstance().getMainMouseSource(), pos,
                        ModifierKeys::shiftModifier | ModifierKeys::leftButtonModifier, 1.f,
                        0, 0, 0, 0, editor.get(), editor.get(), Time(), pos, Time(), 1, false);
        editor->mouseDown(down);
        editor->mouseUp(down);
        if (!waitEdit() || ui.synP(71, 2) != (priority + 2) % 3 || ui.synP(69, 2) != 2)
            return 690;
        snapshot("Studio-priority-panel");
        p.scroll = oldScroll;
        selectView(Face::studioButton);
    }
    MouseWheelDetails glideScroll{};
    int glide = ui.menuValue(192);
    glideScroll.deltaY = glide > 64 ? -.1f : .1f;
    editor->mouseWheelMove(mouse(475, 225), glideScroll);
    if (!waitEdit() || ui.menuValue(192) == glide || ui.menuValue(192) != ui.synP(73, 7))
        return 676;
    const int track = ui.synV(275, 2);
    for (int i = 1; i <= 4; ++i) {
        click(714, 102);
        if (!waitEdit() || ui.synV(275, 2) != (track + i) % 4)
            return 691;
    }
    editor->mouseExit(mouse(0, 0));
    snapshot("Studio-synth");
    click(255, 196);
    if (!waitEdit() || ui.synP(69, 2))
        return 677;
    // A display field uses the same vertical gesture as a dial.
    auto startDrag = mouse(460, 226);
    auto endDrag = mouse(460, glide > 64 ? 258 : 194).position;
    auto dragEvent = MouseEvent(startDrag.source, endDrag, startDrag.mods, 1.f, 0, 0, 0, 0, editor.get(),
                                editor.get(), Time(), startDrag.position, Time(), 1, true);
    int previousGlide = ui.menuValue(192);
    editor->mouseDown(startDrag);
    editor->mouseDrag(dragEvent);
    editor->mouseUp(dragEvent);
    if (!waitEdit() || std::abs(ui.menuValue(192) - previousGlide) < 20)
        return 682;
    click(330, 132);
    if (ui.stPicker != Face::oscCat)
        return 702;
    ui.studioClosePicker();
    const int superCat = ui.editVersion() >= 309 ? 6 : 4;
    ui.studioPick(Face::oscCat, superCat, true);
    if (!waitEdit() || ui.synWave(ui.synV(11, 6)) != "Super Saw")
        return 703;
    snapshot("Studio-super");
    ui.studioPick(Face::oscCat, 0, true);
    if (!waitEdit())
        return 704;
    click(250, 132);
    if (ui.stPicker != Face::oscType)
        return 705;
    ui.studioClosePicker();
    click(460, 132);
    if (ui.stPicker != Face::oscWave)
        return 706;
    ui.studioClosePicker();
    click(330, 93);
    if (ui.stPicker != Face::oscWave)
        return 620;
    snapshot("Studio-waves");
    click(309, 193);
    if (!waitEdit() || ui.stPicker || ui.synWave(ui.synV(11, 6)) != "Saw")
        return 621;
    selectView(1);
    if (ui.synV(11, 6) != 2)
        return 622;
    selectView(Face::studioButton);
    auto at = mouse(600, 216).position;
    MouseEvent popup(Desktop::getInstance().getMainMouseSource(), at, ModifierKeys::rightButtonModifier, 1.f, 0,
                     0, 0, 0, editor.get(), editor.get(), Time(), at, Time(), 1, false);
    editor->mouseDown(popup);
    editor->mouseUp(popup);
    if (ui.contextId != 183)
        return 623;
    auto learn = ui.contextRow(0).getCentre();
    click(learn.x, learn.y);
    if (ui.learnId != 183 || !editor->keyPressed(KeyPress(KeyPress::escapeKey)) || ui.learnId)
        return 624;
    auto node = mouse(891.f + 70 * ui.menuValue(266) / 127.f, 99);
    editor->mouseMove(node);
    if (!ui.studioHot(Face::SK::envNode, 266))
        return 678;
    snapshot("Studio-envelope");
    editor->mouseDown(node);
    editor->mouseDrag(mouse(926, 99));
    editor->mouseUp(node);
    if (!waitEdit() || std::abs(ui.menuValue(266) - 64) > 1)
        return 608;
    editor->mouseMove(mouse(600, 216));
    if (!ui.studioCaption(Face::SK::dial, 183, "Cutoff").contains("Hz"))
        return 679;
    click(656, 60);
    if (ui.studioSynth != 1)
        return 680;
    snapshot("Studio-lfo");
    if (!ui.synV(119, 2))
        click(785, 100);
    if (!waitEdit() || !ui.synV(119, 2))
        return 683;
    MidiBuffer motionMidi;
    auto advanceMotion = [&] {
        p.processBlock(block, motionMidi);
        motionMidi.clear();
        ui.timerCallback();
    };
    advanceMotion();
    float lastPhase = ui.stLfoPhase;
    advanceMotion();
    if (ui.stLfoPhase == lastPhase || ui.stLfoPhase != (p.synthMotion[0].load() & 65535) / 65535.f)
        return 684;
    click(736, 60);
    if (ui.studioSynth != 2)
        return 681;
    if (!ui.menuValue(167))
        click(565, 100);
    if (!waitEdit() || !ui.menuValue(167))
        return 685;
    motionMidi.addEvent(MidiMessage::noteOn(1, 60, (uint8)102), 0);
    advanceMotion();
    if (!ui.stGate || ui.stArpStep < 0 || ui.stArpStep >= ui.synLength())
        return 686;
    snapshot("Studio-arp");
    motionMidi.addEvent(MidiMessage::noteOff(1, 60), 0);
    advanceMotion();
    if (ui.stGate || ui.stArpStep != -1)
        return 687;
    click(565, 100);
    if (!waitEdit())
        return 688;
    click(816, 60);
    if (ui.studioSynth != 3)
        return 692;
    for (int mode : {0, 1, 3, 4, 5, 2}) {
        click(572.f + 50 * mode, 102);
        if (!waitEdit() || ui.synP(64, 3) != mode)
            return 693;
    }
    int rate = ui.synVibRateStep(), amount = ui.synV(340, 6);
    MouseWheelDetails vibWheel{};
    vibWheel.deltaY = rate < 60 ? .1f : -.1f;
    editor->mouseWheelMove(mouse(592, 216), vibWheel);
    if (!waitEdit() || ui.synVibRateStep() != rate + (rate < 60 ? 1 : -1) ||
        !ui.studioReadout(275, ui.menuValue(275)).contains("Hz"))
        return 694;
    vibWheel.deltaY = amount < 50 ? .1f : -.1f;
    editor->mouseWheelMove(mouse(696, 216), vibWheel);
    if (!waitEdit() || ui.synV(340, 6) != amount + (amount < 50 ? 1 : -1))
        return 695;
    ui.setPanelValue(277, 35); // 0.9 s, in between the four panel settings
    if (!waitEdit() || ui.synVibReadout(277) != "0.9 s")
        return 696;
    for (int d : {11, 19, 1, 6}) {
        click(795, 216);
        if (!waitEdit() || ui.synDelay() != d)
            return 697;
    }
    advanceMotion();
    auto vibState = p.vibratoMotion[0].load();
    advanceMotion();
    if (!(vibState >> 16) || vibState == p.vibratoMotion[0].load())
        return 698;
    editor->mouseExit(mouse(0, 0));
    snapshot("Studio-vibrato");
    click(590, 60);
    motionMidi.addEvent(MidiMessage::noteOn(1, 72, (uint8)100), 0);
    advanceMotion();
    if (ui.stNote != 72)
        return 699;
    motionMidi.addEvent(MidiMessage::noteOff(1, 72), 0);
    advanceMotion();
    if (ui.stNote != 60)
        return 700;
    int cutoff = ui.menuValue(183);
    click(146, 472);
    if (ui.assignMorph != 0 || !ui.morphLocked())
        return 609;
    MouseWheelDetails scroll{};
    scroll.deltaY = ui.menuValue(183) > 64 ? -.1f : .1f;
    int initial = ui.menuValue(183);
    editor->mouseWheelMove(mouse(607, 216), scroll);
    if (!waitEdit() || ui.menuValue(183) == initial)
        return 610;
    snapshot("Studio-morph");
    click(146, 472);
    if (ui.assignMorph != -1 || ui.menuValue(183) != cutoff)
        return 611;
    for (int i = 0; i < 6; ++i) {
        click(300.f + 162.5f * i, 270);
        if (ui.studioFx != i)
            return 612;
        int before = ui.fxRead(ui.fxSwitches[i]);
        click(233.f + 162.5f * i, 275);
        if (!waitEdit() || ui.fxRead(ui.fxSwitches[i]) == before)
            return 613;
        if (i == 3) {
            snapshot("Studio-delay");
            click(438, 334);
            if (ui.stPicker != 225)
                return 625;
            click(515, 309);
            if (!waitEdit() || ui.fxRead(359, 4) != 3)
                return 626;
            click(989, 340);
            if (!waitEdit() || ui.studioReadout(213, ui.menuValue(213)).contains("ms"))
                return 627;
        }
    }
    click(48, 516);
    if (!ui.stSplitOpen)
        return 651;
    auto point = [&](int j, int index) { click(136.f + index * 712.f / 12, 55.f + 36 * j); };
    point(0, 0);
    point(2, 0);
    point(1, 5);
    if (!waitEdit() || ui.editRead(40, 4) != 10 || ui.editRead(48, 4) != 4)
        return 628;
    click(950, 516);
    if (!waitEdit() || ui.edit.io.zones[2] != 12)
        return 629;
    auto highBand = mouse(950, 516);
    editor->mouseDown(highBand);
    editor->mouseDrag(mouse(180, 516));
    editor->mouseUp(highBand);
    if (!waitEdit() || ui.edit.io.zones[2] != 15)
        return 630;
    auto marker = mouse(ui.studioKey(60).getX(), 516);
    editor->mouseDown(marker);
    editor->mouseDrag(mouse(ui.studioKey(72).getX(), 516));
    editor->mouseUp(marker);
    if (!waitEdit() || ui.editRead(48, 4) != 6)
        return 631;
    click(250, 516);
    if (!waitEdit() || ui.edit.io.zones[2] != 3)
        return 632;
    click(1140, 20);
    if (ui.stSplitOpen)
        return 652;
    editor->mouseExit(mouse(0, 0));
    snapshot("Studio-split");
    click(480, 20);
    if (!ui.stSplitOpen)
        return 653;
    click(1008, 91);
    if (!waitEdit() || ui.studioFade(1) != 1 || ui.studioGain(2, 72) != .5f || ui.studioGain(2, 66) != 1 ||
        ui.studioGain(2, 78) != 0)
        return 654;
    point(0, 8); // Low cannot cross Mid.
    if (ui.editRead(41, 1))
        return 655;
    point(0, 3);
    if (!waitEdit())
        return 656;
    point(2, 9);
    if (!waitEdit() || ui.editRead(41, 3) != 7)
        return 657;
    click(1130, 55);
    if (!waitEdit() || ui.studioFade(0) != 2)
        return 658;
    click(187, 205); // Organ A, first zone
    if (!waitEdit() || ui.focused != 3 || ui.edit.io.zones[3] != 1)
        return 659;
    auto span = mouse(500, 275); // Piano A, middle two zones
    editor->mouseDown(span);
    editor->mouseDrag(mouse(770, 275));
    editor->mouseUp(mouse(770, 275));
    if (!waitEdit() || ui.focused != 0 || ui.edit.io.zones[0] != 6)
        return 660;
    click(1060, 348);
    if (!waitEdit() || ui.focused != 2 || ui.edit.io.zones[2] != 8)
        return 661;
    click(752, 472);
    if (!waitEdit() || ui.edit.io.zones[2] == 8)
        return 662;
    click(824, 472);
    if (!waitEdit() || ui.edit.io.zones[2] != 8)
        return 663;
    click(45, 170);
    if (!waitEdit() || ui.editRead(40, 1) || ui.editRead(41, 3) != 7)
        return 664;
    click(45, 170);
    if (!waitEdit() || !ui.editRead(40, 1))
        return 665;
    editor->mouseExit(mouse(0, 0));
    snapshot("Studio-zones");
    if (!editor->keyPressed(KeyPress(KeyPress::escapeKey)) || ui.stSplitOpen)
        return 666;
    for (int w : {900, 1200, 1800}) {
        editor->setSize(w, Face::windowHeight(w));
        click(48, 516);
        if (!ui.stSplitOpen)
            return 667;
        editor->mouseMove(mouse(1008, 91));
        if (!ui.studioHot(Face::SK::fade, 4))
            return 668;
        editor->mouseMove(mouse(510, 275));
        if (!ui.studioHot(Face::SK::zone, 1))
            return 669;
        editor->mouseMove(mouse(ui.studioEdge(1), 172));
        if (!ui.studioHot(Face::SK::split, 1))
            return 670;
        click(1140, 20);
        if (ui.stSplitOpen)
            return 671;
        editor->mouseMove(mouse(600, 216));
        if (!ui.studioHot(Face::SK::dial, 183))
            return 672;
        for (int n = 21; n <= 108; ++n) {
            auto b = Face::studioKey(n);
            auto e = mouse(b.getCentreX(), b.getBottom() - 6);
            editor->mouseDown(e);
            if (!p.keyboard.isNoteOn(1, n))
                return 614;
            editor->mouseUp(e);
            if (p.keyboard.isNoteOn(1, n))
                return 615;
        }
    }
    editor->setSize(1200, 672);
    selectView(3);
    if (!editor->keyPressed(KeyPress(KeyPress::escapeKey)) || ui.view != Face::studioView)
        return 616;
    p.getStateInformation(stored);
    selectView(0);
    p.setStateInformation(stored.getData(), (int)stored.getSize());
    if (!waitEdit() || p.view != Face::studioView || ui.canUndo() || ui.canRedo())
        return 617;
    ui.timerCallback();
    for (int i = 1; i <= 65; ++i)
        ui.setPanelValue(97, i);
    for (int i = 64; i > 0; --i) {
        click(752, 472);
        if (ui.menuValue(97) != i)
            return 643;
    }
    if (ui.canUndo() || !ui.canRedo())
        return 644;
    for (int i = 2; i <= 65; ++i) {
        click(824, 472);
        if (ui.menuValue(97) != i)
            return 645;
    }
    if (ui.canRedo() || !ui.canUndo())
        return 646;
    p.setStateInformation(original.getData(), (int)original.getSize());
    if (!waitEdit())
        return 618;
    ui.timerCallback();
    if (ui.view != 0)
        return 619;
    std::cout << "PASS: Studio hover captions, split points, crossfades and zone assignment at 3 sizes"
              << std::endl;
    std::cout << "PASS: Panel Shift priority, Studio KBD TRK, Vibrato modes, rate, amount, delay and phase" << std::endl;
    std::cout << "PASS: Studio Poly/Mono/Legato, priority, Glide wheel/drag, LFO and Arp cursors"
              << std::endl;
    std::cout << "PASS: Panic, multi-step undo/redo, drag grouping, branching and history reset" << std::endl;
    std::cout << "PASS: Studio views, library, layer power, drawbars, ADR, Morph, six FX, 88 keys, recall"
              << std::endl;
}
