// Only atomic meter / transport snapshots cross from the audio thread.
double stNow = 0, stStrike = -1e6, stRelease = -1e6;
float stEnergy = 0, stLfoPhase = 0, stLfoValue = 0, stFxPhase = 0;
float stHeldLevels[3][8]{}, stLastPhase[3]{};
int stArpStep = -1, stNote = 60;
bool stGate = false;
float studioBeatHz() const {
    auto tempo = p.clockInfo.load() & 65535;
    return tempo ? tempo / 600.f : 2.f;
}
float studioSyncHz(int i) const {
    return studioBeatHz() * std::ldexp(i % 2 ? 1.5f : 1.f, i / 2 - 4);
}
float studioFilterSweep() const {
    // Draw the nominal filter ADR for the most recent key, including an
    // early release. This is a preview, independent of the selected ADR tab.
    const double age = (stGate ? stNow : stRelease) - stStrike;
    if (age < 0 || stStrike < 0)
        return 0;
    const double attack = synTimeMs(menuValue(263), 0);
    const int decay = menuValue(264);
    double level = age < attack   ? age / attack
                   : decay == 127 ? 1.
                                  : std::exp(-4. * (age - attack) / synTimeMs(decay, 1));
    if (!stGate)
        level *= std::exp(-4. * (stNow - stRelease) / synTimeMs(menuValue(265), 2));
    return float(level) * menuValue(185) / 127.f;
}
void studioMotion(double now) {
    const float dt = jlimit(0.f, .1f, float((now - stNow) * .001));
    stNow = now;
    bool gate = false, attack = false;
    int note = -1;
    const int priority = isSyn(focused) && synP(69, 2) ? synP(71, 2) : 0;
    for (int n = 21; n <= 108; ++n) {
        if (!p.lights[n].load() && n != held)
            continue;
        if (editRead(40, 1) && studioGain(focused, n) <= 0)
            continue;
        gate = true;
        if (note < 0 || priority == 2 || (!priority && (!keyLit[n] || (!attack && n == stNote))))
            note = n;
        attack |= !keyLit[n];
    }
    if (stGate && p.pedal && editRead(layerBits[focused] + (isSyn(focused) ? 63 : focused < 2 ? 9 : 8), 1))
        gate = true;
    if (note >= 0 || !gate)
        stNote = note >= 0 ? note : 60;
    if (gate && (!stGate || (attack && (!isSyn(focused) || !synP(69))))) {
        stStrike = now;
    }
    if (stGate && !gate)
        stRelease = now;
    stGate = gate;
    const float last = stEnergy;
    float peak = std::sqrt(jmax(stPeak[0], stPeak[1]));
    stEnergy = jmin(1.f, jmax(peak * 1.8f, stEnergy - 1.5f * dt));
    if (stSplitOpen || stPicker || libraryView.isVisible())
        return;
    auto dirty = [&](int x, int y, int w, int h) {
        repaint(SBox(float(x), float(y + 52), float(w), float(h))
                    .transformedBy(AffineTransform::scale(getWidth() / 1200.f, getHeight() / 672.f))
                    .getSmallestIntegerContainer());
    };
    bool moving = stEnergy > 0 || last > 0 || now - stStrike < 1500;
    if (focused < 2 && moving)
        dirty(216, 56, 296, 136);
    if (isSyn(focused)) {
        if (synP(0) && !synP(80) && moving)
            dirty(435, 74, 76, 36);
        auto motion = p.synthMotion[synLayer].load(std::memory_order_relaxed);
        int next = int(motion >> 24) - 1, previous = stArpStep;
        stArpStep = next < 0 || !menuValue(167) ? -1 : (next + synLength() - 1) % synLength();
        if (stPage == stArpEdit && previous != stArpStep)
            dirty(292, 335, 900, 111);
        if (synV(119, 2)) {
            stLfoPhase = (motion & 65535) / 65535.f;
            stLfoValue = ((motion >> 16) & 255) / 127.5f - 1.f;
            if (synV(121, 3) == 4) {
                auto &samples = stHeldLevels[synLayer];
                if (stLfoPhase < stLastPhase[synLayer])
                    std::move(samples + 1, samples + 8, samples);
                samples[7] = stLfoValue;
                stLastPhase[synLayer] = stLfoPhase;
            }
        } else if (studioSynth == 1) {
            // Target Off suspends the DSP. Keep a rate preview in the editor.
            int v = menuValue(180);
            float hz = synV(124) ? studioSyncHz(v * 17 / 128) : float(synLfoHz(v));
            stLfoPhase = std::fmod(stLfoPhase + dt * jmin(10.f, hz), 1.f);
        }
        if (studioSynth == 1 || (studioSynth == 3 && synP(64, 3)) ||
            (studioSynth == 2 && previous != stArpStep) ||
            (studioSynth == 0 &&
             (gate || moving || now - stRelease < 2 * synTimeMs(menuValue(265), 2) + 100)))
            dirty(548, 116, 296, 80);
        if (gate || now - stRelease < synTimeMs(menuValue(262 + studioEnv * 3), 2) + 100)
            dirty(880, 84, 296, 112);
    }
    if (stPage != stEffects)
        return;
    if (studioFx < 2) {
        int id = studioFx ? 206 : 204, v = menuValue(id);
        float hz = studioModHz(id, v);
        if (!studioFx && fxCanSync() && fxRead(1)) {
            int i = v * 15 / 128;
            hz = studioSyncHz(i);
        }
        if (studioRateControl(id)) {
            stFxPhase = std::fmod(stFxPhase + dt * jmin(hz, 9.f), 1.f);
            dirty(880, 312, 296, 108);
        }
    }
    if (moving && studioFx != 2 && studioFx != 3)
        dirty(880, 312, 296, 108);
}
static void studioHalo(Graphics &g, SBox b, bool round = false) {
    for (int k = 4; k > 0; --k) {
        g.setColour(Colour(0xff009dff).withAlpha(.09f + .04f * (4 - k)));
        if (round)
            g.fillEllipse(b.expanded(k * 2.3f));
        else
            g.fillRoundedRectangle(b.expanded(k * 1.25f), 4 + k);
    }
    g.setColour(Colour(0xff63e6ff));
    if (round)
        g.drawEllipse(b, 1.6f);
    else
        g.drawRoundedRectangle(b, 3, 1.3f);
}
// Small oscillator glyphs, like the instrument display. WAVE and FM symbols
// describe the family; these are not scopes of the post-filter audio.
void studioOscillator(Graphics &g, int type, const String &group, int item, String name) const {
    Graphics::ScopedSaveState save(g);
    g.reduceClipRegion(436, 75, 74, 34);
    const float amount = menuValue(181) / 127.f;
    const bool stack = group == "SUPER" || group == "MULTI";
    const int n = group == "SUPER" ? 5 : group == "MULTI" ? (item >= 4 ? 3 : 2) : 1;
    const bool square = name.contains("Square"), pulse = name.contains("Pulse");
    const float h = 9.f + 2.f * stEnergy;
    for (int j = 0; j < n; ++j) {
        const float offset = (j - (n - 1) * .5f) * (2.6f + 2 * amount);
        const float x = 473 + offset - (stack ? 21.f : 29.f), y = 92 - offset * .7f;
        const float w = stack ? 42.f : 58.f;
        Path line;
        line.startNewSubPath(x, y + h);
        if (square || pulse) {
            float edge = x + w * (square ? .5f : name.contains("10") ? .1f : .33f);
            line.lineTo(x, y - h);
            line.lineTo(edge, y - h);
            line.lineTo(edge, y + h);
            line.lineTo(x + w, y + h);
        } else if (name.contains("Saw")) {
            line.lineTo(x, y - h);
            line.lineTo(x + w, y + h);
        } else if (name.contains("Triangle")) {
            line.lineTo(x + w * .5f, y - h);
            line.lineTo(x + w, y + h);
        } else {
            line.clear();
            for (int i = 0; i <= 64; ++i) {
                float t = i / 64.f, a = t * MathConstants<float>::twoPi;
                float v = std::sin(a);
                if (type == 1 || type == 2)
                    v = std::sin(a + (1 + 3 * amount) * std::sin(a * (2 + item % 5)));
                else if (name.contains("Noise"))
                    v = std::sin(i * 41.13f) * std::cos(i * 1.73f);
                else if (type == 3 || stack)
                    v = .66f * v + .33f * std::sin(a * (item % 6 + 2));
                if (i)
                    line.lineTo(x + t * w, y - h * v);
                else
                    line.startNewSubPath(x, y - h * v);
            }
        }
        g.setColour(Colour(stLCD));
        g.strokePath(line, PathStrokeType(stack ? 1.15f : 1.8f));
    }
}
void studioInstrument(Graphics &g, SBox b, int type) const {
    Graphics::ScopedSaveState save(g);
    g.reduceClipRegion(b.toNearestInt());
    g.addTransform(AffineTransform::translation(b.getX(), b.getY()));
    stFill(g, {0, 0, 296, 136}, 0xff202224);
    // Cropped piano plate, soundboard, strings and dampers, in local coordinates.
    g.addTransform(AffineTransform::rotation(-.24f, 233, 102));
    auto line = [&](float x, float y, float x2, float y2, float w, uint32 colour) {
        g.setColour(Colour(colour));
        g.drawLine(x, y, x2, y2, w);
    };
    auto pin = [&](float x, float y, float r, uint32 c) {
        g.setColour(Colour(c));
        g.fillEllipse(x - r, y - r, r * 2, r * 2);
    };
    if (type == 0 || type == 1) {
        Path body;
        body.startNewSubPath(105, 186);
        if (type == 0) {
            body.lineTo(105, 143);
            body.cubicTo(105, 95, 160, 118, 194, 75);
            body.cubicTo(225, 32, 221, -4, 270, -4);
            body.lineTo(356, -4);
        } else {
            body.lineTo(105, 66);
            body.lineTo(356, 66);
        }
        body.lineTo(356, 186);
        body.closeSubPath();
        g.setColour(Colour(0xffa57040));
        g.fillPath(body);
        g.setColour(Colour(0xff0b0c0d));
        g.strokePath(body, PathStrokeType(13));
        g.reduceClipRegion(body);
        for (int i = 0; i < 48; ++i) {
            float x = 116.f + i * 4.4f;
            float top = type == 0 ? 118 - 108.f / (1 + std::exp((200 - x) * .062f)) : 78;
            line(x, top, x - 10, 180, 2.8f, 0xff583b24);
            line(x, top, x - 10, 180, 1.2f, 0xffedc584);
            pin(x, top, 1.65f, 0xff232324);
            pin(x, top - .5f, .85f, 0xffefe4cc);
        }
        for (int i = 0; i < 4; ++i) {
            float x = 144.f + 48 * i;
            line(x, 10, x + 13, 173, 9, 0xaa211712);
            line(x, 10, x + 10, 173, 6, 0xffc29861);
            line(x - 2, 10, x + 8, 173, 1, 0xffefcc94);
        }
        line(100, 148, 340, 71, 6, 0xff702a1c);
        for (int i = 0; i < 30; ++i)
            line(101, 155.f + 3 * i, 332, 70.f + 3 * i, 1, 0xffe5b373);
        g.setColour(Colour(0xffdfb476));
        g.strokePath(body, PathStrokeType(17));
        g.setColour(Colour(0xff0d0f10));
        g.strokePath(body, PathStrokeType(12));
        g.setColour(Colour(0xff64605c));
        g.strokePath(body, PathStrokeType(2));
    } else {
        const uint32 body = type == 2 ? 0xff916041 : type == 3 ? 0xff9d3929 : 0xff455962;
        stFill(g, {105, 66, 242, 125}, 0xff101213, 7);
        stFill(g, {111, 71, 242, 19}, body, 2);
        line(110, 92, 350, 92, 2, 0xffb3b0a4);
        for (int i = 0; i < 21; ++i) {
            float x = 117 + i * 11.f;
            if (type == 3)
                stFill(g, {x, 76, 8, 10}, i % 2 ? 0xffe3caa3 : 0xff272829, 1);
            else if (i % 2)
                pin(x, 82, 4, 0xff151617);
            stFill(g, {x, 99, 10, 60}, 0xffe1dbcb, 1);
            if (i % 7 != 2 && i % 7 != 6)
                stFill(g, {x + 7, 98, 7, 36}, 0xff17181a, 1);
        }
    }
    g.setGradientFill(ColourGradient(Colour(0xff202224), 143, 50, Colour(0x00202224), 210, 100, false));
    g.fillRect(80, -40, 300, 250);
    if (stEnergy > 0) {
        g.setColour(Colour(0xffffd190).withAlpha(stEnergy * .21f));
        g.fillRect(110, -40, 260, 250);
    }
}
