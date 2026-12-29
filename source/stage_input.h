// Full-width panel and shared hardware hit testing in elevation coordinates.
static constexpr float span = 2260.f, leftEdge = 1130.f, travel = 5460.f - leftEdge - span;
Image stripImage = ImageCache::getFromMemory(BinaryData::panel_strip_jpg, BinaryData::panel_strip_jpgSize);
float panelLeft() const {
    return leftEdge + travel * p.scroll.load() / 10000.f;
}
static constexpr float thumbWidth = 1180.f * span / (span + travel);
float thumbLeft() const {
    return 10.f + (1180.f - thumbWidth) * p.scroll.load() / 10000.f;
}
void paintScroll(Graphics &g) {
    g.setColour(Colour(0xff16181c));
    g.fillRect(0, 400, 1200, 24);
    g.setColour(Colour(0xff0a0c0e));
    g.fillRoundedRectangle(10, 402, 1180, 20, 5);
    float x = thumbLeft();
    g.setGradientFill(ColourGradient(Colour(0xff626a73), 0, 402, Colour(0xff373c43), 0, 422, false));
    g.fillRoundedRectangle(x, 403, thumbWidth, 18, 4);
    g.setColour(Colour(0xffec704c));
    g.fillRoundedRectangle(x + 4, 403, thumbWidth - 8, 2, 1);
    const char *sections[] = {"ORGAN", "PIANO", "PROGRAM", "SYNTH", "EFFECTS"};
    const float mids[] = {1810, 2460, 3000, 3910, 4960};
    for (int i = 0; i < 5; i++) {
        float pos = 10 + 1180 * (mids[i] - leftEdge) / (span + travel);
        label(g, {pos - 48, 405, 96, 16}, sections[i], 13, pos >= x && pos < x + thumbWidth ? paper : grey);
    }
}
bool isDial(int id) const {
    return id == 97 || id == 98 || id == 127 || id == 141 || (id >= 170 && id <= 172) || id == 179 ||
           id == 180 || (id >= 181 && id <= 185) || id == 191 || id == 192 || id == 194 ||
           (id >= 204 && id <= 217);
}
int hardwareAt(Point<float> a) const {
    if (a.y < 54 || a.y >= (view ? 400 : 234))
        return -1;
    auto b = a.transformedBy(projection().inverted());
    if (!view) {
        if (Rectangle<float>(795, 318, 167, 110).contains(b))
            return 234;
        if (Rectangle<float>(956, 446, 105, 224).contains(b))
            return 235;
    }
    for (int j = 0; j < 9; j++)
        if (std::abs(b.x - centres[88 + j][0]) < 40 && b.y > 607 && b.y < 888)
            return 88 + j;
    for (int i : faders)
        if (std::abs(b.x - centres[i][0]) < 42 && b.y >= 322 && b.y < 559)
            return i;
    int best = -1;
    float dist = 2.f;
    for (int i = 97; i < 232; i++) {
        if (std::find(std::begin(faders), std::end(faders), i) != std::end(faders))
            continue;
        bool tall = i == 128 || i == 158 || i == 187 || i == 190 || i == 195 || i == 196 || i == 203 ||
                    (i >= 218 && i <= 220);
        float dx = std::abs(b.x - centres[i][0]) / (tall ? 26.f : isDial(i) ? 45.f : 40.f);
        float dy = std::abs(b.y - centres[i][1]) / (tall ? 45.f : isDial(i) ? 45.f : 28.f);
        if (dx <= 1 && dy <= 1 && dx * dx + dy * dy < dist) {
            best = i;
            dist = dx * dx + dy * dy;
        }
    }
    if (Rectangle<float>(2864, 517, 279, 145).contains(b))
        return 232;
    if (Rectangle<float>(3677, 330, 294, 149).contains(b))
        return 233;
    return best;
}
int activeId = -1, turns = 0, startScroll = 0;
float downX = 0, downY = 0, scrollGrip = 0;
double downTime = 0;
bool addLayer = false;
void scrollPanel(float x) {
    float fraction = activeId == -3 ? (x - scrollGrip - 10) / (1180 - thumbWidth)
                                    : startScroll * .0001f - (x - downX) * span / 1200 / travel;
    p.scroll = jlimit(0, 10000, roundToInt(10000 * fraction));
    repaint();
}
void activateLayer(int ui) {
    if (!p.artistPanel().kinds[ui] && !(edit.io.force & (1 << ui))) {
        remember();
        edit.io.force |= 1 << ui;
        if (isSyn(ui)) {
            writeField(layerBits[ui] + 80, 1, 0);
            if (!editRead(layerBits[ui], 1) && edit.paths[ui].isEmpty())
                writeField(layerBits[ui], 1, 1);
        }
        if (!p.level(ui)) {
            rememberControl(Piano::levelParam + ui);
            p.level(ui) = 70;
        }
    }
}
bool needsPianoSound(int ui) const {
    return ui < 2 && !p.artistPanel().kinds[ui] && edit.paths[ui].isEmpty() && !currentIsInit();
}
static constexpr int bendRanges[] = {1, 2, 3, 4, 5, 7, 10, 12, 24};
void setBendRange(int base, int index) {
    editWrite(base + 58, 1, 1);
    editWrite(base + 59, 4, index);
    flash("PITCH STICK", String(bendRanges[index]) + " st");
}
void setSynthPan(int bit, int raw) {
    writeField(bit, 7, raw & 127);
    flash("SYNTH PAN", raw == 0 ? String("Centre") :
              String(raw < 0 ? "Left " : "Right ") + String(std::abs(raw) / 6));
}
void layerButton(int ui, bool longPress) {
    if (panelTransfer == PanelTransfer::copy) {
        captureLayerTransfer(ui);
        panelTransfer = PanelTransfer::idle;
        return flash("COPY LAYER", partName[ui], "Shift + Mon/Copy to paste");
    }
    if (panelTransfer == PanelTransfer::paste) {
        if (!pasteLayerTransfer(ui))
            return flash("PASTE LAYER", "Incompatible target", "Choose the same section");
        return;
    }
    int scene = p.scene.load(), mask = sectionMask(ui), bit = 1 << ui;
    auto &current = p.layers[scene];
    if (shifted) {
        int target = selected(ui);
        bool pitch = ui == 4 || ui == 1 || ui == 5;
        if (ui == 6) {
            const int bit = 2759 + 31 * synLayer;
            PanelChoices m;
            m.style = PanelChoices::pan;
            m.addSectionHeader(String(partName[target]) + "    /    Pan");
            for (int n = -60; n <= 60; n += 6) {
                String text = n == 0 ? "Centre" : String(n < 0 ? "L " : "R ") + String(std::abs(n) / 6);
                m.addItem(61 + n, text, true, (n & 127) == editRead(bit, 7));
            }
            panelMenu(m, [this, bit](int id) { setSynthPan(bit, id - 61); });
            return;
        }
        if (ui == 5 && longPress) {
            PanelChoices m;
            const int b = layerBits[target] + 59;
            m.style = PanelChoices::bend;
            m.addSectionHeader(String(partName[target]) + "    /    Pitch stick range");
            int i = 0;
            for (int semitones : bendRanges) {
                m.addItem(i + 1, String(semitones) + " st", true, editRead(b, 4) == i);
                ++i;
            }
            panelMenu(m, [this, b](int n) { setBendRange(b - 59, n - 1); });
            return;
        }
        int pos = target < 2      ? layerBits[target] + (pitch ? 8 : 9)
                  : isSyn(target) ? layerBits[target] + (pitch ? 58 : 63)
                  : pitch         ? 468
                                  : layerBits[target] + 8;
        editWrite(pos, 1, !editRead(pos, 1));
        return flash(partName[target], pitch ? "Pitch Stick" : "Sustain Pedal",
                     editRead(pos, 1) ? "On" : "Off");
    }
    focusLayer(ui);
    if (longPress || (addLayer && (current & bit))) {
        if (current & bit)
            rememberLayer(scene);
        current.fetch_and(~bit);
    } else {
        if (needsPianoSound(ui))
            return pickSound(ui);
        activateLayer(ui);
        if (!(current & bit)) {
            rememberLayer(scene);
            current = (current.load() & ~(addLayer ? 0 : mask)) | bit;
        }
    }
    if (!(current & bit))
        for (int k = 0; k < 7; ++k)
            if (current & mask & (1 << k)) {
                focusLayer(k);
                break;
            }
    flash(partName[ui], current & bit ? "Focused" : "Off", soundName(ui));
}
void sectionButton(int sec, bool solo) {
    int ui = selected(sec == 0 ? 3 : sec == 1 ? 0 : 2);
    int s = p.scene.load(), mask = sectionMask(ui);
    auto &layers = p.layers[s];
    auto &memory = p.rememberedMask[s][sec];
    if (layers & mask)
        memory = layers & mask;
    if (!solo && (layers & mask)) {
        rememberLayer(s);
        layers.fetch_and(~mask);
    } else {
        if (!memory) {
            if (needsPianoSound(ui))
                return pickSound(ui);
            activateLayer(ui);
            memory = 1 << ui;
        }
        rememberLayer(s);
        layers = (solo ? 0 : layers.load()) | memory;
    }
    focusLayer(ui);
    flash(sec == 0 ? "ORGAN" : sec == 1 ? "PIANO" : "SYNTH", solo ? "Solo" : (layers & mask) ? "On" : "Off");
}
// A latched assignment changes only the selected source offset. Keep the
// base knob unchanged while showing the requested endpoint on the OLED.
bool morphDial(int id, int delta) {
    if (assignMorph < 0 || shifted)
        return false;
    int syn = synKnobIndex(id);
    bool fx = id >= 204 && id <= 217;
    if (syn < 0 && !fx)
        return false;
    if (id == 192 || id == 216 || (id >= 210 && id <= 212)) {
        flash("MORPH", "No destination");
        return true;
    }
    if (!fx)
        focusLayer(synUI());
    int bit = fx ? fxKnobs[id - 204] : synKnobBit(syn);
    int offset = bit + (id == 213 ? 14 : 7) + 8 * assignMorph;
    int base = fx ? fxRead(bit, 7) : editRead(bit, 7);
    if (id == 182)
        base = synSigned(base, 7);
    int n = base + dialMorphDelta(id, fx ? fxRead(offset, 8) : editRead(offset, 8));
    n = arpRange(id) ? changeRange(n, delta)
        : id == 182  ? jlimit(-60, 60, n + delta)
                     : jlimit(0, 127, n + delta);
    if (arpRange(id) && n / 8 == jlimit(0, 12, base / 8))
        n = base;
    if (delta) {
        int depth = id == 182 ? jlimit(-127, 127, roundToInt((n - base) * 127.f / 120.f)) : n - base;
        if (fx)
            fxWrite(offset, 8, 127 + depth);
        else
            synWrite(offset, 8, 127 + depth);
    }
    flash("MORPH ASSIGN", String(base) + "   ->   " + String(n), partName[focused]);
    return true;
}
void hardwareAction(int id, int delta = 0, bool longPress = false) {
    if (int e = encoderIndex(id); e >= 0 && delta)
        encoderAngle[e] = std::remainder(encoderAngle[e] + delta * MathConstants<float>::pi / 12.f,
                                         MathConstants<float>::twoPi);
    if (id == 158 || id == 203) {
        if (latch || sectionEdit || assignMorph >= 0 || p.solo >= 0 ||
            programDial != ProgramDial::select || bankMode != BankMode::idle) {
            latch = false;
            exitProgramUI();
            flashTop.clear();
        } else {
            latch = true;
            flash("SHIFT", "Next control", "Click again to exit");
        }
        shifted = latch;
        return;
    }
    if (id == 232 && programDial == ProgramDial::clock && p.programReady())
        return nextKbs();
    if (id == 232)
        return useToolbar(5);
    if (id == 233)
        return synthAction(190, 0);
    for (int i = 0; i < 7; ++i)
        if (switches[i] == id)
            return layerButton(i, longPress);
    if (id == 102 || id == 117 || id == 159)
        return sectionButton(id == 102 ? 0 : id == 117 ? 1 : 2, longPress);
    if (morphDial(id, delta))
        return;
    if (id <= 130) {
        focusLayer(id <= 116 ? 3 + orgLayer : pnoLayer);
        sectionAction(id, delta);
    } else if (id <= 157)
        programAction(id, delta);
    else if (id <= 198) {
        focusLayer(synUI());
        if (!delta)
            flashTop.clear();
        synthAction(id, delta);
    } else {
        fxAction(id, delta);
        focusLayer(focused);
    }
}
bool delayedButton(int id) const {
    return id == 102 || id == 117 || id == 159 ||
           std::find(std::begin(switches), std::end(switches), id) != std::end(switches);
}
bool canUseHardware(int id) const {
    if (bankMode == BankMode::store && id >= 138 && id <= 140)
        return true;
    if (bankMode != BankMode::idle && id != 137 && (id < 141 || id > 144) &&
        (id < 146 || id > 153) && id != 158 && id != 203)
        return false;
    // Allow banking through pending loads without writing into the old patch.
    if (id == 232)
        return true;
    if (p.programReady())
        return generation == p.generation;
    return liveSlot < 0 && ((id == 141 && programDial == ProgramDial::select) || id == 142 || id == 143 ||
                            (id >= 146 && id <= 153));
}
bool startHardware(const MouseEvent &e, Point<float> a) {
    if (a.y < 54 || a.y >= 424)
        return false;
    syncEditor();
    activeId = -1;
    downX = a.x;
    downY = a.y;
    downTime = Time::getMillisecondCounterHiRes();
    startScroll = p.scroll;
    if (view == 1 && a.y >= 400) {
        activeId = -3;
        scrollGrip = a.x - thumbLeft();
        if (scrollGrip < 0 || scrollGrip > thumbWidth)
            scrollGrip = thumbWidth * .5f;
        scrollPanel(a.x);
        return true;
    }
    int id = hardwareAt(a);
    if (id < 0) {
        if (view == 1) {
            activeId = -2;
            return true;
        }
        return false;
    }
    if (!canUseHardware(id))
        return true;
    if (id < 131 || id > 133)
        morphTransfer = MorphTransfer::idle;
    if (id == 97 || id == 98) {
        recorded = false;
        flash(id == 97 ? "MASTER LEVEL" : "ROTARY DRIVE",
              String(id == 97 ? roundToInt(p.knobs[0]->get() * 100) : p.drive.load()));
        return false;
    }
    if (id == 234 || id == 235) {
        activeId = id;
        turns = p.morph[0];
        return true;
    }
    recorded = false;
    shifted = latch || e.mods.isShiftDown() || e.mods.isPopupMenu();
    addLayer = e.mods.isCtrlDown() || e.mods.isCommandDown();
    turns = 0;
    activeId = id;
    repaint();
    if (id < 97) {
        slider = id - 88 + 11;
        focusLayer(3 + orgLayer);
        beginModelGrip(a);
        slide(a);
        return true;
    }
    for (int i = 0; i < 7; i++)
        if (faders[i] == id) {
            focusLayer(i);
            slider = 47 + i;
            beginModelGrip(a);
            slide(a);
            return true;
        }
    if (!delayedButton(id)) {
        hardwareAction(id);
        commitPatch();
    }
    return true;
}
void mouseWheelMove(const MouseEvent &e, const MouseWheelDetails &wheel) override {
    auto a = local(e);
    if (contextId || learnId) return;
    if (view == settingsView) {
        if (wheel.deltaY != 0)
            settingsInput(a, wheel.deltaY > 0 ? 1 : -1, e.mods.isShiftDown());
        return;
    }
    if (view == studioView) return studioWheel(a, wheel.deltaY);
    if (!view && a.y >= (dockZones ? 392 : 424))
        return mixerWheel(a, wheel.deltaY);
    int id = hardwareAt(a);
    float d = std::abs(wheel.deltaX) > std::abs(wheel.deltaY) ? wheel.deltaX : wheel.deltaY;
    if (!d)
        return;
    if (isDial(id) && std::abs(wheel.deltaY) >= std::abs(wheel.deltaX)) {
        syncEditor();
        if (!canUseHardware(id))
            return;
        morphTransfer = MorphTransfer::idle;
        int step = d > 0 ? 1 : -1;
        recorded = false;
        shifted = latch || e.mods.isShiftDown();
        if (id == 97) {
            auto *q = p.knobs[0];
            q->beginChangeGesture();
            setMacro(0, jlimit(0.f, 1.f, q->get() + step * .01f));
            q->endChangeGesture();
        } else if (id == 98)
            automate(Piano::driveParam, jlimit(0, 127, p.drive.load() + step));
        else
            hardwareAction(id, step);
        commitPatch();
        shifted = latch = false;
    } else if (view == 1 && a.y >= 54 && a.y < 424) {
        p.scroll = jlimit(0, 10000, p.scroll.load() - roundToInt(d * 2900));
        repaint();
    }
}
bool dragHardware(Point<float> a, const MouseEvent &e) {
    if (activeId == -3 || activeId == -2) {
        scrollPanel(a.x);
        return true;
    }
    if ((activeId == 234 || activeId == 235) && !canUseHardware(activeId))
        return true;
    if (activeId == 234) {
        float bend = jlimit(-1.f, 1.f, (a.x - downX) / 55.f);
        p.stick = roundToInt(8192 + bend * (bend > 0 ? 8191 : 8192));
        flash("PITCH STICK", String(roundToInt(bend * 100)) + "%");
        return true;
    }
    if (activeId == 235) {
        automate(Piano::morphParam, jlimit(0, 127, turns + roundToInt(downY - a.y)), true);
        flash("WHEEL", String(p.morph[0].load()));
        return true;
    }
    if (activeId < 0)
        return false;
    if (isDial(activeId) && canUseHardware(activeId)) {
        float step = encoderIndex(activeId) >= 0 || arpRange(activeId) ? 10.f : 1.6f;
        int next = roundToInt((downY - a.y) / (step * (e.mods.isCtrlDown() ? 5.f : 1.f)));
        if (next != turns) {
            hardwareAction(activeId, next - turns);
            turns = next;
            commitPatch();
        }
    }
    return true;
}
void endHardware() {
    if (activeId == 234)
        p.stick = 8192;
    if (activeId >= 0) {
        if (delayedButton(activeId) && canUseHardware(activeId)) {
            hardwareAction(activeId, 0, Time::getMillisecondCounterHiRes() - downTime >= 490);
            commitPatch();
        }
        if (activeId != 158 && activeId != 203)
            shifted = latch = false;
    }
    activeId = -1;
    recorded = false;
    repaint();
}
