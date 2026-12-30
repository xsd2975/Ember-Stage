{
    MemoryBlock original, stored;
    p.getStateInformation(original);
    const int before = ui.view, scroll = p.scroll;
    for (auto &d : Piano::destinations) {
        if (Piano::destination(d.id) != &d || (d.live < 0 && !d.field()))
            return 531;
        Piano::Binding b{d.id, d.scopes(), 12, 114, 2, 2, true, true};
        if (Piano::Binding::unpack(b.pack()).pack() != b.pack())
            return 532;
    }
    for (int i = 0; i < 128; ++i)
        if (ui.velocityCurve().map(i) != i)
            return 533;
    auto send = [&](MidiMessage msg) {
        AudioBuffer<float> audio(2, 128);
        MidiBuffer midi;
        midi.addEvent(msg, 0);
        const ScopedLock lock(p.getCallbackLock());
        p.processBlock(audio, midi);
    };
    auto cc = [&](int number, int value, int channel = 1) {
        send(MidiMessage::controllerEvent(channel, number, value));
    };
    auto at = [&](int id) {
        return Point<float>(ui.centres[id][0], ui.centres[id][1]).transformedBy(ui.projection());
    };
    auto press = [&](Point<float> q) { click(q.x, q.y); };
    auto popup = [&](Point<float> q) {
        auto a = mouse(q.x, q.y).position;
        MouseEvent e(Desktop::getInstance().getMainMouseSource(), a, ModifierKeys::rightButtonModifier, 1.f, 0,
                     0, 0, 0, editor.get(), editor.get(), Time(), a, Time(), 1, false);
        editor->mouseDown(e);
        editor->mouseUp(e);
    };
    selectView(1);
    p.scroll = 5500;
    auto assign = at(131), freq = at(183);
    if (ui.hardwareAt(assign) != 131 || ui.hardwareAt(freq) != 183)
        return 534;
    press(assign);
    press(assign);
    editor->mouseDoubleClick(mouse(assign.x, assign.y));
    if (!ui.morphLocked() || ui.assignMorph != 0)
        return 535;
    int base = ui.synV(213, 7), depth = ui.synV(220, 8);
    MouseWheelDetails wheel{};
    wheel.deltaY = base + depth > 190 ? -.1f : .1f;
    editor->mouseWheelMove(mouse(freq.x, freq.y), wheel);
    if (!waitEdit() || ui.synV(213, 7) != base || ui.synV(220, 8) == depth)
        return 536;
    snapshot("Morph-lock");
    selectView(0);
    if (!ui.morphLocked())
        return 562;
    snapshot("Morph-stage");
    selectView(1);
    auto precise = [&](int v) {
        popup(at(183));
        press(ui.contextRow(3).getCentre());
        if (!ui.enteringValue)
            return false;
        ui.exactValue.setText(String(v), false);
        ui.exactValue.onReturnKey();
        return waitEdit() && !ui.contextId;
    };
    if (!precise(80) || ui.synV(213, 7) != base || ui.endpointValue(183) != 80)
        return 563;
    popup(freq);
    press(ui.contextRow(4).getCentre());
    if (!waitEdit() || ui.synV(220, 8) != 127 || ui.synV(213, 7) != base)
        return 564;
    if (!editor->keyPressed(KeyPress(KeyPress::escapeKey)) || ui.assignMorph >= 0)
        return 537;
    if (!precise(96) || ui.synV(213, 7) != 96)
        return 565;
    popup(freq);
    if (ui.contextId != 183)
        return 538;
    snapshot("Learn-menu");
    press(ui.contextRow(0).getCentre());
    if (ui.learnId != 183)
        return 539;
    int layer = ui.synLayer;
    float master = p.knobs[0]->get();
    cc(7, 0);
    ui.timerCallback();
    if (p.knobs[0]->get() != master || p.mappings->get(7).id != 183 || p.mappings->get(7).layer != layer + 1 ||
        ui.learnId)
        return 540;
    auto filter = [&](int i) { return ui.editRead((516 + 48 * i) * 8 + 213, 7); };
    auto awaitFilter = [&](int i, int v) {
        for (int t = 0; t < 400; ++t) {
            Thread::sleep(5);
            ui.syncEditor();
            if (filter(i) == v && !p.busy())
                return true;
        }
        return false;
    };
    int other = (layer + 1) % 3;
    ui.focusLayer(other ? other + 4 : 2);
    cc(7, 42);
    if (!awaitFilter(layer, 42) || ui.synLayer != other || p.knobs[0]->get() != master)
        return 541;
    p.mappings->set(7, {183});
    cc(7, 57);
    if (!awaitFilter(other, 57))
        return 542;
    ui.beginLearn(131);
    cc(123, 0);
    if (p.mappings->listen != -2)
        return 543;
    cc(7, 90);
    ui.timerCallback();
    if (!ui.conflict || p.mappings->get(7).id != 183)
        return 544;
    click(890, 27);
    if (ui.learnId || p.mappings->get(7).id != 183)
        return 545;
    ui.beginLearn(131);
    cc(7, 35);
    ui.timerCallback();
    click(792, 27);
    cc(7, 64);
    if (p.morph[0] != 64 || p.mappings->get(7).id != 131)
        return 546;
    p.mappings->set(7, {131, 0, 12, 112, 1, 0, true, true});
    cc(7, 10);
    if (p.morph[0] != 64)
        return 547;
    cc(7, 90);
    cc(7, 127);
    if (p.morph[0] != 12)
        return 548;
    p.mappings->set(7, {131, 0, 0, 127, 1, 1});
    cc(7, 1);
    if (p.morph[0] != 13)
        return 549;
    cc(7, 127);
    if (p.morph[0] != 12)
        return 550;
    p.mappings->set(127, {132, 0, 0, 127, 1, 2});
    cc(7, 65, 2);
    if (p.morph[0] != 12 || p.morph[1] != 1)
        return 551;
    ui.openSettings(Face::mappingTab);
    popup(ui.settingsRow(0).getCentre());
    cc(7, 96);
    if (p.mappings->get(7).id || std::abs(p.knobs[0]->get() - 96 / 127.f) > .001f)
        return 552;
    p.mappings->set(21, {183, 1, 15, 104, 1, 0, false, true});
    p.mappings->set(22, {184, 1});
    p.mappings->set(23, {217, 3});
    ui.selectMapping(21);
    ui.flashTop.clear();
    snapshot("Mapping");
    ui.openSettings(Face::velocityTab);
    auto curvePoint = [&](int x, int y) { return ui.velocityPos((float)x, (float)y); };
    auto addPoint = [&](Point<float> pos) {
        press(pos);
        press(pos);
        editor->mouseDoubleClick(mouse(pos.x, pos.y));
    };
    auto movePoint = [&](Point<float> from, Point<float> to) {
        editor->mouseDown(mouse(from.x, from.y));
        editor->mouseDrag(mouse(to.x, to.y));
        editor->mouseUp(mouse(to.x, to.y));
    };
    movePoint(curvePoint(64, 64), curvePoint(64, 84));
    if (ui.velocityCurve().map(64) != 84 || p.velocityInput(64) != 84)
        return 882;
    popup(curvePoint(64, 84));
    if (ui.velocityCurve().map(64) != 64)
        return 883;
    addPoint(curvePoint(50, 71));
    movePoint(curvePoint(50, 71), curvePoint(64, 80));
    auto m = ui.velocityCurve();
    if (m.nodes.size() != 3 || m.nodes[1].x != 64 || m.nodes[1].y != 80)
        return 553;
    addPoint(curvePoint(100, 110));
    movePoint(curvePoint(100, 110), curvePoint(10, 12));
    if (ui.velocityCurve().nodes[2].x != 65 || ui.velocityCurve().nodes[2].y != 80)
        return 884;
    popup(curvePoint(65, 80));
    addPoint(curvePoint(64, 80));
    if (ui.velocityCurve().nodes.size() != 2)
        return 885;
    XmlElement oldProfile("EmberControllers");
    p.saveControllers(oldProfile);
    oldProfile.setAttribute("version", 1);
    const int oldValues[]{3, 48, 55, 109, 126};
    for (int i = 0; i < 5; ++i)
        oldProfile.setAttribute("v" + String(i), oldValues[i]);
    if (!p.restoreControllers(&oldProfile))
        return 886;
    for (int i = 1; i < 5; ++i) {
        int start = Piano::VelocityMap::anchors[i - 1], span = Piano::VelocityMap::anchors[i] - start;
        for (int j = 0; j <= span; ++j)
            if (p.velocityInput(start + j) != oldValues[i - 1] +
                (j * (oldValues[i] - oldValues[i - 1]) + span / 2) / span)
                return 887;
    }
    m.fixed = 101;
    ui.writeVelocity(m);
    send(MidiMessage::noteOn(1, 60, (uint8)45));
    if (p.lastStrike != ((45 << 8) | 101) || !p.lights[60])
        return 554;
    send(MidiMessage::noteOn(1, 60, (uint8)0));
    if (p.lights[60] || p.lastStrike != ((45 << 8) | 101))
        return 555;
    ui.settingsPage().rows[11].change(1);
    for (int i = 0; i < 120; ++i)
        p.velocityInput(12 + (i * 23) % 51 + (i * 13) % 46);
    ui.fitVelocity();
    if (ui.velocityCurve().fixed || ui.velocityCurve().map(32) >= 32)
        return 556;
    addPoint(curvePoint(64, 72));
    auto fitted = ui.velocityCurve();
    int mid = (fitted.nodes[1].x + 64) / 2;
    auto handle = curvePoint(mid, fitted.map(mid));
    movePoint(handle, handle.translated(0, 22));
    auto bent = ui.velocityCurve();
    if (bent.nodes.size() != 5 || bent.nodes[1].bend >= 0)
        return 888;
    for (int i = 1; i <= 127; ++i)
        if (p.velocityInput(i) != bent.map(i) || bent.map(i) < bent.map(i - 1))
            return 889;
    ui.settingsPage().rows[11].change(1);
    for (int i = 0; i < 120; ++i)
        p.velocityInput(12 + (i * 23) % 51 + (i * 13) % 46);
    ui.flashTop.clear();
    ui.settingsHover({-1, -1});
    std::cout << "PASS: velocity nodes, bends, deletion, legacy profile and 127 MIDI values" << std::endl;
    p.velocityInput(84);
    ui.timerCallback();
    snapshot("Velocity");
    XmlElement profile("EmberControllers");
    p.saveControllers(profile);
    auto curve = p.velocityMap.load();
    p.getStateInformation(stored);
    if (p.selectLive(0).failed() || !waitEdit() || p.velocityMap.load() != curve || p.mappings->get(21).id != 183)
        return 566;
    p.restoreControllers(nullptr);
    if (p.mappings->get(21).id || ui.velocityCurve().map(32) != 32)
        return 557;
    p.setStateInformation(stored.getData(), (int)stored.getSize());
    if (!waitEdit() || !p.mappings->get(21).pickup || p.velocityMap.load() != curve)
        return 558;
    if (!p.restoreControllers(&profile))
        return 559;
    auto malformed = profile;
    malformed.setAttribute("x1", 1);
    if (p.restoreControllers(&malformed) || p.velocityMap.load() != curve)
        return 890;
    profile.getFirstChildElement()->setAttribute("cc", 123);
    if (p.restoreControllers(&profile) || p.mappings->get(21).id != 183)
        return 560;
    p.setStateInformation(original.getData(), (int)original.getSize());
    if (!waitEdit())
        return 561;
    ui.timerCallback();
    selectView(before);
    p.scroll = scroll;
    p.reset();
    std::cout << "PASS: Morph lock, " << std::size(Piano::destinations)
              << " MIDI targets, pickup, conflicts, focused layers, velocity and recall" << std::endl;
}
