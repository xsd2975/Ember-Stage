static bool studioContinuous(SK k) {
    return k == SK::dial || k == SK::track || k == SK::bar || k == SK::envNode;
}
static int studioDestination(StudioHit h) {
    if (studioContinuous(h.kind) || h.kind == SK::toggle || h.kind == SK::cycle)
        return h.id;
    if (h.kind == SK::action && h.id == oscWave)
        return 288;
    if (h.kind == SK::voice)
        return 197;
    if (h.kind == SK::vibrato)
        return 198;
    if (h.kind == SK::assign)
        return 131 + h.id;
    if (h.kind == SK::action && (h.id == 500 || h.id == 501))
        return 145;
    return 0;
}
void studioHover(Point<float> a) {
    auto h = studioLayout(nullptr, a);
    if (h.kind != stHot.kind || h.id != stHot.id) {
        stHot = h;
        repaint();
    }
    bool horizontal = h.kind == SK::track || h.kind == SK::zone || h.kind == SK::split ||
                      (h.kind == SK::envNode && (h.id - 260) % 3 != 1);
    setMouseCursor(horizontal                                        ? MouseCursor::LeftRightResizeCursor
                   : studioContinuous(h.kind) || h.kind == SK::pitch ? MouseCursor::UpDownResizeCursor
                   : (h.kind != SK::none && h.kind != SK::octave) || toolbarAt(a) >= 0
                       ? MouseCursor::PointingHandCursor
                       : MouseCursor::NormalCursor);
}
void studioAction(int id) {
    const int base = layerBits[focused];
    auto flip = [&](int bit) { editWrite(bit, 1, !editRead(bit, 1)); };
    switch (id) {
    case 500:
    case 501:
        automate(Piano::sceneParam, id - 500);
        break;
    case source:
        pickSound(focused);
        break;
    case parts:
        openLayerLibrary(layerSection(focused), true, false);
        break;
    case lowerOct:
    case upperOct:
        octave(focused, id == lowerOct ? -1 : 1);
        break;
    case toggleSustain:
        flip(base + (isSyn(focused) ? 63 : focused < 2 ? 9 : 8));
        break;
    case toggleStick:
        flip(isSyn(focused) ? base + 58 : focused < 2 ? base + 8 : 468);
        break;
    case softRelease:
    case stringRes:
    case pedalNoise:
        flip(base + 52 + id - softRelease);
        break;
    case organMemoryButton:
        organPreset();
        break;
    case closeMic:
        remember();
        edit.organOptions ^= 4;
        break;
    case oscMode:
        if (synP(80))
            setExternMode(false);
        if (!synP(0))
            synthAction(189, 0);
        break;
    case sampleMode:
        pickSound(focused);
        break;
    case extMode:
        setExternMode(!synP(80));
        break;
    case extSettings:
        extLayer = synLayer;
        openSettings(externTab);
        break;
    case arpSync:
        synWrite(synPerf() + 166, 1, !synP(166));
        break;
    case lfoSync:
        synWrite(synVoice() + 124, 1, !synV(124));
        break;
    case fastComp:
    case delaySync:
    case pingPong:
    case analogDelay: {
        int bit = id == fastComp ? 231 : id == pingPong ? 325 : id == analogDelay ? 324 : studioFx ? 233 : 1;
        fxWrite(bit, 1, !fxRead(bit));
        break;
    }
    case tapDelay:
        fxTap();
        break;
    case globalFx:
    case groupFx: {
        const ScopedValueSetter<bool> shift(shifted, true);
        fxAction(id == globalFx ? 225 + studioFx : fxBus() < 3 ? 201 : 202, 0);
        break;
    }
    case undoButton:
    case redoButton:
        undoPatch(id == redoButton);
        break;
    case zonesButton:
    case splitButton:
    case doneSplit:
        toggleStudioSplit();
        break;
    case bypassSplit:
        flip(40);
        break;
    }
}
void studioDown(Point<float> a, const MouseEvent &e) {
    StudioHit h = studioLayout(nullptr, a);
    if (stPicker) {
        int picker = stPicker;
        studioClosePicker();
        if (h.kind == SK::option && !e.mods.isPopupMenu() && p.programReady() && generation == p.generation) {
            recorded = false;
            studioPick(picker, h.id, true);
            if (pending)
                commitPatch();
        }
        return;
    }
    if (h.kind == SK::key) {
        stDrag = h;
        studioTouch(a);
        return repaint();
    }
    if (!p.programReady() || generation != p.generation)
        return;
    if (e.mods.isPopupMenu()) {
        int id = studioDestination(h);
        if (Piano::destination(id))
            openContext(id, a);
        return;
    }
    recorded = false;
    const int id = h.id;
    if ((h.kind == SK::cycle || h.kind == SK::action) && studioHasList(id)) {
        stPicker = id;
        stPickerGeneration = generation;
        stPickerFocus = Piano::encodeFocus(uiFocus());
        setWantsKeyboardFocus(true);
        if (isShowing())
            grabKeyboardFocus();
        return repaint();
    }
    if (studioContinuous(h.kind) || h.kind == SK::zone || h.kind == SK::split || h.kind == SK::pitch) {
        stDrag = h;
        if (h.kind == SK::zone && h.id / 4 != focused)
            focusLayer(h.id / 4);
        stGeneration = generation;
        stFocus = Piano::encodeFocus(uiFocus());
        if (studioContinuous(h.kind)) {
            stStart = menuValue(id);
            int k = Piano::destination(id)->live;
            if (k >= 0 && k < 6)
                p.knobs[stParam = k]->beginChangeGesture();
            if (id >= 88 && id <= 96)
                slider = 11 + id - 88;
        }
        if (h.kind != SK::dial && h.kind != SK::envNode)
            studioDrag(a, e);
        return;
    }
    switch (h.kind) {
    case SK::voice:
    case SK::vibrato:
        studioPick(studioDestination(h), id, true);
        break;
    case SK::point: {
        int j = id / 12, note = id % 12;
        if (note && !studioPointValid(j, note))
            break;
        enablePoint(j, note);
        break;
    }
    case SK::fade:
        editWrite(56 + 2 * (id / 3), 2, id % 3);
        break;
    case SK::layer:
        if (!p.artistPanel().kinds[id])
            p.solo = -1;
        focusLayer(id);
        break;
    case SK::solo:
        mixerSolo(id);
        break;
    case SK::assign:
        if (assignMorph == id) {
            lockedSource = assignMorph = -1;
            flashTop.clear();
        } else
            lockMorph(id);
        break;
    case SK::toggle:
        if (id == 112)
            organAction(id);
        else
            setPanelValue(id, menuValue(id) >= 64 ? 0 : 127);
        break;
    case SK::cycle:
        studioPick(id, e.mods.isShiftDown() ? -1 : 1);
        break;
    case SK::action:
        studioAction(id);
        break;
    case SK::fx:
        studioFx = id;
        break;
    case SK::synthTab:
        studioSynth = id;
        break;
    case SK::envTab:
        studioEnv = id;
        break;
    default:
        break;
    }
    if (pending)
        commitPatch();
    repaint();
}
void studioDrag(Point<float> a, const MouseEvent &e) {
    if (stDrag.kind == SK::none)
        return;
    if (stDrag.kind == SK::key) {
        studioTouch(a);
        return repaint();
    }
    if (stGeneration != p.generation || !p.programReady() || stFocus != Piano::encodeFocus(uiFocus()))
        return;
    auto b = stDrag.box;
    const int id = stDrag.id;
    float v = 0;
    switch (stDrag.kind) {
    case SK::zone:
        return assignZone(focused, id % 4, zoneIndex(a.x, true));
    case SK::split:
        return movePoint(id, a.x, true);
    case SK::pitch:
        stStart = jlimit(0, 127, roundToInt((587 - a.y) * 127 / 44));
        p.stick = roundToInt(stStart * 16383.f / 127);
        return repaint();
    case SK::track:
        v = (a.x - b.getX()) / b.getWidth();
        break;
    case SK::bar:
        v = id == 131 ? (587 - a.y) / 44 : (a.y - 117) / 112;
        break;
    case SK::envNode: {
        int j = (id - 260) % 3;
        v = j == 0 ? (a.x - 891) / 70 : j == 1 ? (179 - a.y) / 74 : (1162 - a.x) / 80;
        break;
    }
    case SK::dial:
        v = stStart / 127.f - e.getDistanceFromDragStartY() / (e.mods.isShiftDown() ? 1000.f : 155.f);
        break;
    default:
        return;
    }
    int value = jlimit(0, 127, roundToInt(127 * v));
    if (arpRange(id))
        value = 8 * jmin(12, value / 8);
    if (value != menuValue(id))
        setPanelValue(id, value, true);
}
void studioUp() {
    if (stDrag.kind == SK::pitch)
        p.stick = 8192;
    if (stParam >= 0)
        p.knobs[stParam]->endChangeGesture();
    stParam = -1;
    stDrag = {};
}
void studioDouble(Point<float> a) {
    auto h = studioLayout(nullptr, a);
    if (h.kind == SK::assign)
        return lockMorph(h.id);
    if (studioContinuous(h.kind) && p.programReady() && p.generation == generation) {
        studioUp();
        setPanelValue(h.id, -1);
    }
}
void studioWheel(Point<float> a, float dy) {
    if (dy == 0 || stPicker || stDrag.kind != SK::none)
        return;
    syncEditor();
    if (!p.programReady() || generation != p.generation)
        return;
    auto h = studioLayout(nullptr, a);
    int delta = dy > 0 ? 1 : -1;
    recorded = false;
    if (studioContinuous(h.kind)) {
        int v = menuValue(h.id);
        auto &d = *Piano::destination(h.id);
        if (arpRange(h.id))
            v = changeRange(v, delta);
        else if (h.id == 275)
            v = roundToInt((synVibRateStep() + delta) * 127.f / 60);
        else if (h.id == 276)
            v = roundToInt((synV(340, 6) + delta) * 127.f / 50);
        else if (h.id >= 88 && h.id <= 96)
            v += 16 * delta;
        else if (d.live >= 10 && d.live <= 16 && !editEndpoint(h.id))
            v = roundToInt((roundToInt(v * 100.f / 127) + delta) * 127.f / 100);
        else if (d.field() && d.field()->limit < 0 && !editEndpoint(h.id)) {
            auto f = *d.field();
            int raw = synSigned(Piano::MidiMap::decode(f, Piano::fieldCode(f, edit, v), edit), f.width) + delta;
            v = raw < 0 ? 64 - roundToInt(raw * 64.f / f.limit) : 64 - roundToInt(raw * 63.f / f.limit);
        } else
            v += delta;
        setPanelValue(h.id, jlimit(0, 127, v));
    } else if (h.kind == SK::voice || h.kind == SK::vibrato)
        studioPick(studioDestination(h), delta);
    else if (h.kind == SK::octave)
        octave(focused, delta);
    else if (h.kind == SK::cycle || (h.kind == SK::action && h.id >= oscType && h.id <= oscWave))
        studioPick(h.id, delta);
    if (pending)
        commitPatch();
    repaint();
}
