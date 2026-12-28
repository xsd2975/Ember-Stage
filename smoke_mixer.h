{
    MemoryBlock original;
    p.getStateInformation(original);
    selectView(0);
    auto tap = [&](Rectangle<float> b) { click(b.getCentreX(), b.getCentreY()); };
    auto sweep = [&](float x, float y, float to) {
        editor->mouseDown(mouse(x, y));
        editor->mouseDrag(mouse(to, y));
        editor->mouseUp(mouse(to, y));
    };
    tap(ui.mixerSource(0));
    if (!ui.libraryView.isVisible() || ui.libraryView.page != Face::Library::pianos)
        return 721;
    ui.libraryView.close();
    auto solo = ui.mixerStrip(0).getX() + 125;
    click(solo, 440);
    if (p.solo != 0)
        return 722;
    click(solo, 440);
    if (p.solo != -1)
        return 723;
    tap(ui.mixerTab(false));
    if (!ui.dockSound || ui.knob(ui.dockDial(4)) != 4 || ui.stripAt(ui.dockDial(4)) != -1)
        return 724;
    tap(ui.mixerTab(false));
    if (ui.dockSound)
        return 725;
    p.mixerVisible = true;
    strike(0, 60);
    strike(0, 60);
    ui.mixerMeters();
    if (ui.mixPeak[0] <= 0 || ui.stPeak[0] <= 0 || ui.mixPeak[3] > 0)
        return 726;
    for (int i : {3, 2}) {
        tap(ui.artistBox(i));
        if (!waitEdit())
            return 727;
    }
    tap(ui.miniKeys(0));
    if (!ui.dockZones || ui.focused != 0)
        return 728;
    for (int j = 0; j < 3; ++j)
        ui.enablePoint(j, 0);
    ui.commitPatch();
    if (!waitEdit())
        return 729;
    for (int k : {5, 3, 7}) {
        tap(ui.zoneMarker(k));
        if (!waitEdit())
            return 730;
    }
    if (ui.editRead(41, 3) != 7 || !ui.zonesEnabled())
        return 731;
    sweep(ui.zoneX(7), 410, ui.zoneX(8));
    if (!waitEdit() || ui.studioPoint(2) != 8)
        return 732;
    tap(ui.zoneFade(0, 1));
    tap(ui.zoneFade(2, 2));
    if (!waitEdit() || ui.studioFade(0) != 1 || ui.studioFade(2) != 2)
        return 733;
    click(160, ui.zoneLane(3).getCentreY());
    click(1100, ui.zoneLane(2).getCentreY());
    sweep(ui.zoneX(3) + 40, ui.zoneLane(0).getCentreY(), ui.zoneX(5) + 30);
    if (!waitEdit() || ui.edit.io.zones[0] != 6 || ui.edit.io.zones[3] != 1 || ui.edit.io.zones[2] != 8 ||
        ui.studioGain(3, 48) != .5f)
        return 734;
    ui.flashTop.clear();
    snapshot("Stage-zones-preview");
    for (int w : {900, 1800, 1200}) {
        editor->setSize(w, Face::windowHeight(w));
        sweep(ui.zoneX(5), 410, ui.zoneX(10));
        if (!waitEdit() || ui.studioPoint(1) != 7)
            return 738;
        tap(ui.historyBox(0));
        if (!waitEdit() || ui.studioPoint(1) != 5)
            return 739;
        tap(ui.historyBox(1));
        if (!waitEdit() || ui.studioPoint(1) != 7)
            return 740;
        tap(ui.historyBox(0));
        if (!waitEdit() || ui.studioPoint(1) != 5)
            return 741;
    }
    tap(ui.zoneEnable());
    if (!waitEdit() || ui.zonesEnabled() || ui.editRead(41, 3) != 7)
        return 735;
    tap(ui.zoneEnable());
    if (!waitEdit() || !ui.zonesEnabled() || !editor->keyPressed(KeyPress(KeyPress::escapeKey)) || ui.dockZones)
        return 736;
    p.mixerVisible = false;
    p.setStateInformation(original.getData(), (int)original.getSize());
    if (!waitEdit())
        return 737;
    ui.timerCallback();
    std::cout << "PASS: Stage 88 layer meters, solo, library, mixer and aligned split editor" << std::endl;
}
