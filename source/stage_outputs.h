// Output menu, manual p. 59. Program 1-4 choose the field on each page.
// Overview uses the seven Program buttons in display order.
int outPage = 0, outField = 0;
static constexpr int outOrder[] = {0, 6, 1, 2, 3, 4, 5};
static constexpr const char *outNames[] = {"Organ",   "Piano A", "Piano B", "Synth A",
                                           "Synth B", "Synth C", "Rotary"};
static constexpr const char *outChannels[] = {"1-2", "3-4", "1", "2", "3", "4", "12+34"};
static constexpr const char *outBus[] = {"Main", "Sub I", "Sub II", "Sub III"};
void outputMenu() {
    exitProgramUI();
    programDial = ProgramDial::outputs;
    outPage = outField = 0;
    flashTop.clear();
    if (view && (panelLeft() > 2630.f || panelLeft() + span < 3260.f))
        p.scroll = 3600;
    repaint();
}
int outPart() const {
    constexpr int first[] = {0, 0, 0, 2, 4, 0};
    return outOrder[first[outPage] + outField];
}
void outputAction(int id, int delta) {
    flashTop.clear();
    auto &o = p.output;
    bool local = o.perProgram;
    if (id == 142 || id == 143) {
        outPage = jlimit(0, 5, outPage + (id == 142 ? -1 : 1));
        outField = 0;
        return;
    }
    if (id >= 146 && id <= 153) {
        constexpr int count[] = {0, 4, 2, 2, 3, 7};
        if (id - 146 < count[outPage])
            outField = id - 146;
        return;
    }
    if (id != 141 || !delta)
        return;
    if (!outPage) {
        o.perProgram = delta > 0;
        return;
    }
    if (outPage == 1) {
        if (local)
            o.buses[outField] = jlimit(0, 6, o.buses[outField].load() + delta);
        return;
    }
    changeRoute(outPart(), delta);
}
void changeRoute(int i, int delta) {
    auto &o = p.output;
    const bool local = o.perProgram;
    int v = local ? edit.outputs[i] : o.global[i].load();
    // Follow and Auto have the same saved codes in both modes.
    int max = local ? 3 : 6;
    int end = max + (defaultRoutes[i] == 7 ? 1 : i == 6 ? 2 : 0);
    int pos = jlimit(0, end, (v >= 7 ? max + v - 6 : v) + delta);
    int next = pos > max ? pos - max + 6 : pos;
    if (v == next)
        return;
    if (local) {
        remember();
        edit.outputs[i] = (uint8)next;
    } else
        o.global[i] = next;
}
String outputName(int i, bool local, bool compact = false) const {
    auto &o = p.output;
    int v = local ? edit.outputs[i] : o.global[i].load();
    if (v == 7)
        return compact ? "<" : i == 6 ? "Follow Organ" : "Follow " + String(outNames[i - 1]);
    if (v == 8)
        return "Auto";
    if (local && compact)
        return v ? String::charToString('0' + v) : "M";
    return local ? outBus[v] : outChannels[v];
}
void paintOutputs(Graphics &g) {
    auto &o = p.output;
    const bool local = o.perProgram;
    String title = "OUTPUT   " + String(outPage + 1) + "/6";
    if (outPage == 0)
        return displayOLED(g, false, title + "  Mode", local ? "Per Program" : "Global",
                           p.getTotalNumOutputChannels() == 4 ? "Out 1-4 active" : "Stereo   3-4 > 1-2");
    if (outPage == 1)
        return displayOLED(g, false, title + "  Bus",
                           local ? String(outBus[outField]) + "   " + outChannels[o.buses[outField].load()]
                                 : String("Inactive"),
                           local ? "1 Main  2 I  3 II  4 III" : "Per Program only");
    if (outPage < 5) {
        int i = outPart();
        return displayOLED(g, false, title + "  " + outNames[i], outputName(i, local),
                           outPage == 2   ? "1 Organ   2 Rotary"
                           : outPage == 3 ? "1 Piano A   2 Piano B"
                                          : "1 A     2 B     3 C");
    }
    Graphics::ScopedSaveState state(g);
    g.addTransform(AffineTransform::translation(2865.f, 518.f));
    g.reduceClipRegion(0, 0, 277, 143);
    g.fillAll(Colour(0xff050c10));
    label(g, {6, 0, 265, 30}, local ? "6/6  PROGRAM BUS" : "6/6  GLOBAL OUT", 25, 0xffacd4eb);
    constexpr const char *names[] = {"Org", "Rot", "P A", "P B", "S A", "S B", "S C"};
    for (int j = 0; j < 7; ++j) {
        float x = 6.f + 134 * (j / 4), y = 30.f + 28 * (j % 4);
        if (j == outField) {
            g.setColour(Colour(0xffb9ddee));
            g.fillRect(x, y, 130.f, 27.f);
        }
        int colour = j == outField ? 0xff061217 : 0xffebf6ff;
        label(g, {x + 3, y, 58, 27}, String(j + 1) + " " + names[j], 20, colour, Justification::centredLeft);
        label(g, {x + 61, y, 65, 27}, outputName(outOrder[j], local, true), 21, colour, Justification::centredRight);
    }
}
