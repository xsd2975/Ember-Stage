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
void studioAdjust(SK kind, int id, int delta) {
    if (kind == SK::step) {
        const int lane = id / 16, bit = synCell(lane + 2, id % 16);
        int count = lane == 0 ? 4 : lane == 1 ? 2 : 3;
        synWrite(synPerf() + bit, 2, (synP(bit, 2) + count + delta) % count);
        return;
    }
    switch (id) {
    case stTempo:
        taps = 0;
        setProgramTempo(programTempo() + delta);
        break;
    case stTranspose:
        editWrite(62, 1, 1);
        editWrite(63, 4, jlimit(-6, 6, transposeAmount() + delta) & 15);
        break;
    case stBend:
        setBendRange(synPerf(), jlimit(0, 8, synP(59, 4) + delta));
        break;
    case stPan: {
        int bit = 2759 + 31 * synLayer;
        setSynthPan(bit, jlimit(-60, 60, synSigned(editRead(bit, 7), 7) + delta * 6));
        break;
    }
    case stLength:
        synWrite(synPerf() + 198, 4, jlimit(2, 16, synLength() + delta) - 2);
        synStep = jmin(synStep, synLength() - 1);
        break;
    case stPattern: {
        int n = synPattern();
        synPattern(true, n < 0 ? (delta > 0 ? 0 : 4) : (n + 5 + delta) % 5);
        break;
    }
    case stPickup: {
        int bit = layerBits[focused] + 18;
        writeField(bit, 2, (editRead(bit, 2) + 4 + delta) % 4);
        break;
    }
    case stAngle:
        editWrite(508, 3, (editRead(508, 3) + 8 + delta) % 8);
        break;
    }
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
    case stSection:
        sectionEdit = !sectionEdit;
        publishFocus();
        break;
    case stCopyLayer:
        captureLayerTransfer(focused);
        break;
    case stPasteLayer:
        pasteLayerTransfer(focused);
        break;
    case stInitLayer:
        lockedSource = -1;
        initFocusedLayer();
        publishFocus();
        break;
    case stInitSound:
        synInit();
        break;
    case stSectionLoad:
    case stSectionStore:
    case stLayerStore:
        openLayerLibrary(layerSection(focused), id == stLayerStore, id != stSectionLoad);
        break;
    case stClockTap: {
        const ScopedValueSetter<ProgramDial> restore(programDial, programDial);
        tapProgramClock();
        break;
    }
    case stKbs:
        nextKbs();
        break;
    case stTransposeOn:
        flip(62);
        break;
    case stScenePedal:
    case stPedalTap: {
        const ScopedValueSetter<ProgramDial> restore(programDial, programDial);
        const ScopedValueSetter<bool> shift(shifted, true);
        programAction(id == stScenePedal ? 145 : 135, 0);
        break;
    }
    case stAllFxOff:
    case stSyncBars: {
        const ScopedValueSetter<bool> shift(shifted, true);
        if (id == stAllFxOff)
            fxAction(200, 0);
        else
            organPreset();
        break;
    }
    case stPolyPerc:
        setPolyPercussion(!polyPercussion(orgLayer));
        break;
    case stExclude:
    case stKbSync:
    case stPatternOn: {
        const ScopedValueSetter<bool> shift(shifted, true);
        synthAction(id == stExclude ? 166 : id == stKbSync ? 167 : 193, 0);
        break;
    }
    case stFilterGroup:
    case stLfoGroup:
    case stArpGroup:
        synLink(id == stFilterGroup ? 176 : id == stLfoGroup ? 173 : 195);
        break;
    case stCopyProgram:
        captureProgram(copiedProgram);
        flashTop.clear();
        break;
    case stPasteProgram:
        if (flashTop == "REPLACE PROGRAM" && Time::getMillisecondCounterHiRes() < flashUntil) {
            flashTop.clear();
            recallProgram(copiedProgram);
        } else
            flash("REPLACE PROGRAM", "Click again to paste");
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
    case SK::page:
        if (stSplitOpen)
            toggleStudioSplit();
        showStudioPage(id == studioPage() && a.y < 254 ? stEffects : StudioPage(id));
        if (stPage == stArpEdit)
            studioSynth = 2;
        break;
    case SK::less:
    case SK::more:
    case SK::step:
        studioAdjust(h.kind, id, (h.kind == SK::less || e.mods.isShiftDown()) ? -1 : 1);
        break;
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
        stPage = studioPage();
        break;
    case SK::solo:
        mixerSolo(id);
        break;
    case SK::assign: {
        if (assignMorph == id) {
            lockedSource = assignMorph = -1;
            flashTop.clear();
            stClosedMorph = id;
            stMorphExitTime = e.eventTime;
            break;
        }
        // Only suppress a bounce on the same source. Ignored clicks don't extend the window.
        const auto elapsed = e.eventTime.toMilliseconds() - stMorphExitTime.toMilliseconds();
        if (id == stClosedMorph && e.getNumberOfClicks() > 1 && elapsed >= 0 && elapsed < 120)
            break;
        stClosedMorph = -1;
        lockMorph(id);
        break;
    }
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
    } else if (h.kind == SK::step || h.kind == SK::more || h.kind == SK::less)
        studioAdjust(h.kind, h.id, delta);
    else if (h.kind == SK::voice || h.kind == SK::vibrato)
        studioPick(studioDestination(h), delta);
    else if (h.kind == SK::octave)
        octave(focused, delta);
    else if (h.kind == SK::cycle || (h.kind == SK::action && h.id >= oscType && h.id <= oscWave))
        studioPick(h.id, delta);
    if (pending)
        commitPatch();
    repaint();
}
