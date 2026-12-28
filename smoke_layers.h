// A temporary Program bank gives this test its own sibling section files.
{
    MemoryBlock original;
    p.getStateInformation(original);
    auto &lib = ui.libraryView;
    using L = Face::Library;
    auto restore = [&] {
        p.setStateInformation(original.getData(), (int)original.getSize());
        return waitEdit();
    };
    auto press = [&](Rectangle<float> r) {
        auto pt = r.getCentre();
        auto event =
            MouseEvent(Desktop::getInstance().getMainMouseSource(), pt, ModifierKeys::leftButtonModifier, 1.f,
                       0, 0, 0, 0, &lib, &lib, Time(), pt, Time(), 1, false);
        lib.mouseDown(event);
        lib.mouseUp(event);
    };
    ui.hardwareAction(138);
    if (lib.page != L::parts || lib.target != -1 || lib.section != 0 || lib.layersHere() != 1)
        return 280;
    press(L::footer(1));
    if (lib.storing || Face::layerFile(0).existsAsFile())
        return 281;
    lib.close();
    ui.setMemoryProtect(false);
    ui.focusLayer(1);
    ui.shifted = true;
    ui.hardwareAction(139);
    ui.shifted = false;
    if (lib.section != 1 || lib.target != 1 || lib.hits.size() != 3)
        return 282;
    lib.navigate(KeyPress(KeyPress::downKey));
    for (int i = 0; i < 3000 && p.previewState == Piano::Preview::loading; ++i)
        Thread::sleep(10);
    if (p.previewState != Piano::Preview::ready || p.layers[0] != 1 || p.layers[1] != 1)
        return 283;
    lib.navigate(KeyPress(KeyPress::escapeKey));
    if (p.previewState != Piano::Preview::off || p.layers[0] != 1)
        return 284;
    ui.openLayerLibrary(1, true, false);
    press(L::loadBox());
    if (!waitEdit() || p.layers[0] != 3 || p.layers[1] != 1 || p.artistPanel().kinds[1] != 7)
        return 285;
    ui.recorded = false;
    ui.writeField(198 * 8 + 55, 2, 2);
    ui.writeField(222 * 8 + 68, 1, 1);
    ui.commitPatch();
    if (!waitEdit())
        return 286;
    p.level(0) = 56;
    ui.hardwareAction(137);
    ui.hardwareAction(139);
    if (!lib.storing || lib.section != 1 || lib.target != -1)
        return 287;
    lib.search.setText("Two keys / Piano", false);
    lib.apply();
    if (lib.isVisible() || !Face::layerFile(1).existsAsFile())
        return 288;
    ui.focusLayer(0);
    ui.openLayerLibrary(1, true, true);
    lib.search.setText("Round keys / Piano", false);
    lib.apply();
    if (lib.isVisible() || !restore())
        return 289;
    ui.openLayerLibrary(1, false, false);
    if (lib.slots[0].mask != 3 || lib.slots[1].mask != 1)
        return 290;
    snapshot("Layer-preview");
    press(L::loadBox());
    if (!waitEdit() || p.layers[0] != 3 || p.layers[1] != 0 || p.level(0) != 56 ||
        !ui.editRead(222 * 8 + 68, 1))
        return 291;
    if (!restore())
        return 292;
    ui.openLayerLibrary(1, false, false);
    press(L::option(2));
    if (lib.target != 1 || lib.hits.size() != 4 || lib.items[lib.hits[0]].name != "Round keys")
        return 293;
    lib.apply();
    if (!waitEdit() || p.level(1) != 56 || p.layers[0] != 3 || p.layers[1] != 1 ||
        ui.editRead(210 * 8 + 55, 2) != 2 || ui.editRead(198 * 8 + 55, 2) == 2 ||
        !ui.editRead(277 * 8 + 68, 1) || ui.editRead(222 * 8 + 68, 1))
        return 294;
    ui.openLayerLibrary(2, false, false);
    press(L::option(3));
    lib.apply();
    if (!waitEdit() || !(p.layers[0] & 64) || p.layers[1] != 1 || !p.artistPanel().kinds[6])
        return 295;
    ui.openLayerLibrary(0, false, false);
    lib.apply();
    if (!waitEdit() || p.layers[0] != 75 || p.layers[1] != 1 || p.rotary != 1)
        return 296;
    ui.setMemoryProtect(true);
    if (!restore() || !Face::layerFile(1).deleteFile())
        return 297;
    std::cout
        << "PASS: section presets, single layer transfer, preview cancel, write protection, FX and scenes"
        << std::endl;
}
