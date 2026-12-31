// Face geometry in 1200 x 620 design units. Model coordinates use the
// 6400 x 1940 elevation export, including the scrollable close-up.
#include "stage_map.h"
static constexpr int studioView = Piano::studioView;
int view = 0;
bool onModel = false;
Image stage = ImageCache::getFromMemory(BinaryData::stage_jpg, BinaryData::stage_jpgSize);
Image caps = ImageCache::getFromMemory(BinaryData::caps_png, BinaryData::caps_pngSize);
Image shadowAtlas = ImageCache::getFromMemory(BinaryData::shadows_png, BinaryData::shadows_pngSize);
static constexpr int faders[] = {118, 120, 160, 103, 105, 162, 164};
static constexpr int switches[] = {119, 121, 161, 104, 106, 163, 165};
static constexpr int sprites[] = {2, 3, 4, 0, 1, 5, 6};
static constexpr int red = 0xffff7859, green = 0xffd2ff65, paper = 0xfff3efe6, grey = 0xffb0b6be;
String lastPreset;
bool lastOctaves = false;
File presetFolder = File::getSpecialLocation(File::userDocumentsDirectory);
static constexpr int presetButton = 5, saveButton = 7, studioButton = 8, starButton = 9;
static constexpr const char *toolbarNames[] = {"Stage 88", "Panel", "Panic", "Settings", "<",
                                              "", ">", "Save As...", "Studio", ""};
static Rectangle<float> toolbar(int i) {
    static const Rectangle<float> boxes[] = {
        {758, 10, 86, 32}, {847, 10, 75, 32}, {1110, 10, 74, 32}, {1005, 10, 90, 32},
        {189, 11, 32, 30}, {259, 10, 346, 32}, {609, 11, 32, 30}, {656, 11, 95, 30},
        {925, 10, 77, 32}, {225, 10, 34, 32}};
    static_assert(std::size(boxes) == std::size(toolbarNames));
    return boxes[i];
}
static Rectangle<float> scopeBox() { return {519, 11, 52, 30}; }
static int toolbarAt(Point<float> a) {
    if (a.y < 0)
        for (int i = 0; i < (int)std::size(toolbarNames); i++)
            if (toolbar(i).contains(a.translated(0, 52)))
                return i;
    return -1;
}
void presetResult(Result result) {
    if (result.failed())
        AlertWindow::showMessageBoxAsync(MessageBoxIconType::WarningIcon, "Ember Stage",
                                         result.getErrorMessage(), "OK", this);
    repaint();
}
void presetBrowser(bool save) {
    if (save && !p.programReady())
        return presetResult(Result::fail("Wait for the Program to finish loading."));
    browser = std::make_unique<FileChooser>(
        save ? "Save Ember preset" : "Add to Library",
        save ? presetFolder.getChildFile(File::createLegalFileName(p.currentPreset()) + ".emberpreset")
             : presetFolder,
        save ? String("*.emberpreset") : importPatterns());
    int mode = save ? FileBrowserComponent::saveMode | FileBrowserComponent::warnAboutOverwriting
                    : FileBrowserComponent::openMode | FileBrowserComponent::canSelectMultipleItems;
    browser->launchAsync(
        mode | FileBrowserComponent::canSelectFiles,
        [self = Component::SafePointer<Face>(this), save, gen = p.generation.load()](const FileChooser &fc) {
            if (!self || fc.getResults().isEmpty())
                return;
            if (!save) {
                StringArray paths;
                for (const auto &file : fc.getResults()) paths.add(file.getFullPathName());
                self->presetFolder = fc.getResults()[0].getParentDirectory();
                return self->startImport(paths);
            }
            if (save && gen != self->p.generation)
                return self->presetResult(Result::fail("The Program changed. Save again."));
            auto file = fc.getResult();
            if (save && file.getFileExtension().isEmpty()) {
                file = file.withFileExtension("emberpreset");
                if (file.exists()) {
                    self->presetResult(
                        Result::fail("File already exists. Select it directly to confirm replacement."));
                    return;
                }
            }
            self->presetFolder = file.getParentDirectory();
            self->presetFile(file, save);
        });
}
#include "stage_window.h"
Array<File> indexedPrograms;
const Array<File> &programFiles(bool refresh = false) {
    if (!refresh && !indexedPrograms.isEmpty())
        return indexedPrograms;
    indexedPrograms.clear();
    auto dir = p.artistFolder();
    if (dir != File{} && dir.isDirectory()) {
        indexedPrograms = dir.findChildFiles(File::findFiles, true, "*.ns4p");
        for (int i = indexedPrograms.size(); --i >= 0;)
            if (indexedPrograms[i].getRelativePathFrom(dir).startsWithChar('@'))
                indexedPrograms.remove(i);
        indexedPrograms.sort();
    }
    return indexedPrograms;
}
bool currentIsInit() const {
    auto path = p.artistPath();
    return path.isNotEmpty() && p.isInit(File(path));
}
static constexpr const char *soundLabels[] = {
    "String Resonance", "Pedal Noise", "Rotary Bass / Horn", "Rotor Speed",
    "Rotor Acceleration", "Horn Speed", "Horn Acceleration", "Control Pedal", "Swell Pedal",
    "B3 Tonewheel Mode", "B3 Click Level"};
static_assert(std::size(soundLabels) == Piano::soundCount);
static String soundValue(int k, int v) {
    if (k == Piano::pedalLevel)
        v -= Piano::pedalReferenceDb;
    if (k < 2)
        return (v > 0 ? "+" : "") + String(v) + " dB";
    if (k == 2)
        return String(50 - 10 * v) + " / " + String(50 + 10 * v);
    if (k == 7)
        return v ? "Ctrl + Swell" : "Control";
    if (k == 8)
        return v == 2 ? "Wheel Morph" : v ? "Volume" : "Swell";
    if (k == Piano::tonewheelMode)
        return v == 2 ? "Vintage 2" : v ? "Vintage 1" : "Clean";
    return v < 0 ? "Low" : v > 0 ? "High" : "Normal";
}
void useToolbar(int i) {
    if (i < 0)
        return;
    if (i < 2 || i == studioButton) {
        if (view == 0 && (dockZones || dockSound))
            showDock(false, false);
        if (i == studioButton) {
            i = studioView;
            if (view != studioView) {
                exitProgramUI();
                shifted = latch = false;
                panelTransfer = PanelTransfer::idle;
                focusLayer(focused);
            }
        } else if (view == studioView) {
            stSplitOpen = false;
            stPage = stEffects;
            p.solo = -1;
        }
        stHot = {};
        settingsReset = false;
        setWantsKeyboardFocus(stSplitOpen || morphLocked());
        view = i;
        p.view = i;
        repaint();
        return;
    }
    if (i == starButton)
        return (void)starPreset(presetKey());
    if (i == 4 || i == 6) {
        if (libraryView.stepCollection(i == 4 ? -1 : 1))
            return;
        const auto &files = programFiles();
        if (!files.isEmpty()) {
            auto path = p.artistPath();
            int k = path.isEmpty() ? -1 : files.indexOf(File(path));
            if (k < 0)
                k = i == 4 ? 0 : files.size() - 1;
            bankSlot = -1;
            presetResult(p.openArtist(files[(k + files.size() + (i == 4 ? -1 : 1)) % files.size()]));
            return;
        }
        if (!p.programReady())
            return;
        int n = p.presetIndex.load();
        constexpr int count = Piano::comboCount;
        p.selectPreset(n < 0 ? (i == 4 ? count - 1 : 0) : (n + (i == 4 ? count - 1 : 1)) % count);
        repaint();
        return;
    }
    if (i == saveButton)
        return presetBrowser(true);
    if (i == 2) {
        p.panic = true;
        return flash("PANIC", "All notes off");
    }
    if (i == presetButton)
        return libraryView.open(libraryView.programPage());
    if (i == 3)
        openSettings(settingsTab);
}
void paintToolbar(Graphics &g) {
    g.setGradientFill(ColourGradient(Colour(0xff323438), 0, 0, Colour(0xff24262b), 0, 52, false));
    g.fillRect(0, 0, 1200, 52);
    g.setColour(Colour(0xff101114));
    g.fillRect(0, 51, 1200, 1);
    g.setColour(Colour(0xffed6245));
    for (int i = 0; i < 3; i++)
        g.drawLine(20.f + 7 * i, 35, 25.f + 7 * i, 17, 4);
    label(g, {46, 9, 72, 34}, "EMBER", 22, paper);
    label(g, {114, 10, 60, 34}, "STAGE", 18, grey);
    for (int i = 0; i < (int)std::size(toolbarNames); ++i)
        if (i != presetButton && i != starButton)
            cap(g, toolbar(i), toolbarNames[i], i == studioButton ? view == studioView :
                                                i == 3 ? view == settingsView : i < 2 && view == i);
    auto box = toolbar(presetButton);
    g.setColour(Colour(0xff10161a));
    g.fillRoundedRectangle(box.getUnion(toolbar(starButton)), 4);
    starIcon(g, toolbar(starButton), catalog.stars.contains(presetKey()));
    g.setColour(Colour(0xff354149));
    g.drawVerticalLine(259, 16, 36);
    auto scope = libraryView.programPage();
    if (scope != Library::artists) {
        auto marker = scopeBox();
        const int tint = scope == Library::favorites ? 0xffffc45e : 0xff9bc7d4;
        label(g, marker.withTrimmedRight(14), scope == Library::favorites ? "FAV" : scope == Library::manager ? "LIB" : scope == Library::banks ? "BANK" : "USER", 13, tint);
        g.setColour(Colour((uint32)tint));
        auto c = marker.getCentre().withX(marker.getRight() - 7);
        g.drawLine(c.x - 3, c.y - 3, c.x + 3, c.y + 3, 1.4f);
        g.drawLine(c.x - 3, c.y + 3, c.x + 3, c.y - 3, 1.4f);
    }
    label(g, box.reduced(10, 0).withTrimmedRight(scope == Library::artists ? 22 : 82), p.currentPreset(), 17, 0xffd6eef2,
          Justification::centredLeft);
    g.setColour(Colour(0xff9fb2ba));
    Path triangle;
    const float x = box.getRight() - 19.f;
    triangle.addTriangle(x - 5, 23, x + 5, 23, x, 29);
    g.fillPath(triangle);
}
void paintOctaves(Graphics &g) {
    if (!p.octaveLabels)
        return;
    for (int n = 24; n <= 108; n += 12) {
        auto box = keyArea(n);
        label(g, box.withTop(box.getBottom() - 32).withHeight(16), "C" + String(n / 12 - 1), 12, 0xff616368);
    }
}
AffineTransform projection(bool keyboard = false) const {
    if (view == 0)
        return AffineTransform::translation(-100, -20).scaled(1200.f / 6200, 370.f / 1912).translated(0, 54);
    if (keyboard)
        return AffineTransform::translation(-200, -940).scaled(.2f).translated(0, 424);
    return AffineTransform::translation(-panelLeft(), -267)
        .scaled(1200.f / span, 346.f / 652)
        .translated(0, 54);
}
Rectangle<float> keyArea(int n) const {
    auto &k = keyBounds[n - 21];
    return Rectangle<float>(k[0], k[1], k[2], k[3]).transformedBy(projection(true));
}
#include "keybed.h"
#include "stage_editor.h"
#include "stage_fx.h"
#include "stage_input.h"
#include "stage_meters.h"
#include "stage_parts.h"
#include "stage_program.h"
#include "stage_sections.h"
#include "stage_synth.h"
#include "stage_extern.h"
#include "stage_midi.h"
#include "stage_system.h"
#include "stage_outputs.h"
#include "stage_pedals.h"
#include "stage_favorites.h"
#include "stage_import.h"
#include "stage_library.h"
#include "stage_factory.h"
int modelNote(Point<float> a) const {
    if (a.y < (view ? 424 : 235))
        return -1;
    for (int k = 1; k >= 0; --k)
        for (int n = 21; n <= 108; ++n)
            if (black(n) == (k != 0) && keyArea(n).expanded(.5f, 0).contains(a))
                return n;
    return -1;
}
int modelKnob(Point<float> a) const {
    if (!view && !dockZones && a.y > 424) {
        for (int i = 0; i < (dockSound ? 6 : 1); ++i)
            if (a.getDistanceFrom(dockDial(i)) < (i ? 49.f : 41.f))
                return i;
    }
    if (a.y >= 54 && a.y < 424) {
        auto b = a.transformedBy(projection().inverted());
        for (int i : {97, 98})
            if (b.getDistanceFrom(Point<float>(centres[i][0], centres[i][1])) < 48)
                return i == 97 ? 0 : 6;
    }
    return -1;
}
static Rectangle<float> morphBox(int i) {
    return {332.f + i * 144, 12, 134, 30};
}
static Rectangle<float> historyBox(int index) { return {1044.f + index * 73, 12, 66, 30}; }
int modelAt(Point<float> a) const {
    if (a.y < 54) {
        if (canUndo() && historyBox(0).contains(a))
            return 26;
        if (canRedo() && historyBox(1).contains(a))
            return 28;
        if (Rectangle<float>(222, 12, 99, 30).contains(a))
            return 27;
        for (int j = 0; j < 3; j++)
            if (morphBox(j).contains(a))
                return 60 + j;
        return -1;
    }
    if (!view && !dockZones && a.y >= 424)
        return mixerAt(a);
    return -1;
}
bool inTrack(Point<float> a) const {
    int id = hardwareAt(a);
    return (id >= 88 && id < 97) || isDial(id) ||
           std::find(std::begin(faders), std::end(faders), id) != std::end(faders);
}
float grip = 0;
void beginModelGrip(Point<float> a) {
    grip = 0;
    if (!onModel)
        return;
    float y = a.transformedBy(projection().inverted()).y;
    if (slider >= 11 && slider < 20) {
        float diff = y - (665.f + 20.f * barRead(slider - 11));
        if (std::abs(diff) < 60.f)
            grip = diff;
    } else if (slider >= 47 && slider < 54) {
        float diff = y - (536.f - 1.94f * p.level(slider - 47).load());
        if (std::abs(diff) < 21.f)
            grip = diff;
    }
}
void modelSlide(Point<float> a) {
    auto b = a.transformedBy(projection().inverted());
    if (slider >= 11 && slider < 20) {
        int j = slider - 11, v = jlimit(0, 8, roundToInt((b.y - grip - 665.f) / 20.f));
        if (assignMorph >= 0) {
            if (!drawbarPreset())
                return flash("MORPH", "Enable Preset first");
            editWrite(organBits(orgLayer) + 36 + j * 19 + 5 * assignMorph, 5, 8 + v - barRead(j));
            flash("MORPH", "Drawbar " + String(j + 1) + "  " + String(barRead(j)) + " -> " + String(v));
        } else if (v != barRead(j)) {
            barWrite(j, v);
            flash(orgLayer ? "ORGAN B" : "ORGAN A", "Drawbar " + String(j + 1) + "   " + String(v));
        }
        commitPatch();
    }
}
// Atlas tiles are centred on the same pivot as the elevation render.
// The projection in paintBody already includes the zoom and window scales.
void tile(Graphics &g, const Image &atlas, int id, int x, int y, int w = 320, int h = 320) {
    g.setOpacity(1.f);
    g.drawImage(atlas, x - w / 2, y - h / 2, w, h, id % 6 * 320, id / 6 * 320, 320, 320);
}
static void label(Graphics &g, Rectangle<float> box, String s, float size, int colour = paper,
                  int align = Justification::centred) {
    g.setColour(Colour((uint32)colour));
    g.setFont(FontOptions("Bahnschrift", size, Font::plain));
    g.drawFittedText(s, box.toNearestInt(), Justification(align), 1, .74f);
}
static void cap(Graphics &g, Rectangle<float> box, String s, bool lit) {
    g.setColour(Colour(0xff0d0f12));
    g.fillRoundedRectangle(box.expanded(1), 4);
    g.setGradientFill(ColourGradient(Colour(lit ? 0xffc34b37 : 0xff41434a), 0, box.getY(),
                                     Colour(lit ? 0xff8c2c23 : 0xff292c31), 0, box.getBottom(), false));
    g.fillRoundedRectangle(box, 3);
    label(g, box.reduced(4, 0), s, 15, lit ? 0xfffff5e3 : 0xffd9dee6);
}
void led(Graphics &g, float x, float y, int colour) const {
    if (p.dimLeds)
        colour = (int)Colour((uint32)colour).withMultipliedBrightness(.57f).getARGB();
    g.setColour(Colour((uint32)colour).withAlpha(.24f));
    g.fillEllipse(x - 11, y - 11, 22, 22);
    g.setColour(Colour((uint32)colour));
    g.fillEllipse(x - 6, y - 6, 12, 12);
}
void paintBody(Graphics &g, int mask, bool ready) {
    Graphics::ScopedSaveState state(g);
    g.reduceClipRegion(0, 54, 1200, view ? 346 : 370);
    g.addTransform(projection());
    if (view == 0)
        g.drawImage(stage, 0, 0, 6400, 1940, 0, 0, 3200, 970);
    else
        g.drawImageAt(stripImage, 1060, 240);
    // Read each value once so a MIDI update can't separate a cap from its shadow.
    struct Part {
        int id, x, y, v;
    };
    Part controls[16];
    for (int i = 0; i < 9; ++i) {
        int v = barRead(i);
        controls[i] = {i, roundToInt(centres[88 + i][0]), 665 + 20 * v, v};
    }
    for (int i = 0; i < 7; ++i) {
        int level = p.level(i).load();
        controls[9 + i] = {9 + sprites[i], roundToInt(centres[faders[i]][0]), 536 - roundToInt(1.94f * level),
                           level};
    }
    for (auto part : controls)
        tile(g, shadowAtlas, part.id, part.x, part.y);
    paintPanelParts(g, true);
    paintMeters(g, controls, mask);
    paintPanelParts(g, false);
    for (auto part : controls)
        tile(g, caps, part.id, part.x, part.y);
    if (!ready) {
        auto status = p.currentPreset();
        displayOLED(g, false, "PROGRAM", status,
                    status.startsWith("Loading") ? "Loading..." : "Open or select a Program");
        displayOLED(g, true, "SYNTH", "-", {});
        return;
    }
    if (mask & 24)
        led(g, 1564, 305, red);
    if (mask & 3)
        led(g, 2522, 304, red);
    if (mask & 100)
        led(g, 3653, 303, red);
    if (p.rotary) {
        led(g, 1301, 486, red);
        led(g, 1217, 607, red);
    }
    bool toRotary = false;
    if (editRead(347, 1))
        for (int j = 1; j < 6; ++j)
            toRotary |= editRead(8 * fxBytes[j] + 135, 1) && editRead(8 * fxBytes[j] + 405, 4) == 7;
    if (p.rotary || toRotary)
        led(g, (p.rotary ? p.rotary == 2 : p.bypassFast.load()) ? 1262 : 1210, 817, green);
    if (latch)
        for (int id : {158, 203}) {
            g.setColour(Colour(0xffffad51));
            g.drawRoundedRectangle(centres[id][0] - 23, centres[id][1] - 41, 46, 82, 4, 5);
        }
    paintSections(g);
    paintSynth(g);
    paintFx(g);
    paintProgram(g);
    paintMorphLock(g);
    auto x = p.artistPanel();
    for (int j = 0; j < 3; ++j)
        if (x.split[j])
            led(g, 2991.f + 34 * j, 303, 0xffffbc5d);
    int o = organBits(orgLayer), pn = layerBits[pnoLayer];
    if (editRead(o + 8, 1))
        led(g, 1338, 669, red);
    if (editRead(468, 1))
        led(g, 1436, 669, red);
    if (editRead(pn + 9, 1))
        led(g, 2296, 669, red);
    if (editRead(pn + 8, 1))
        led(g, 2394, 669, red);
    if (editRead(40, 1))
        for (int i : {3 + orgLayer, pnoLayer, synUI()}) {
            float left = i < 2 ? 2338.f : isSyn(i) ? 3373.f : 1382.f;
            for (int j = 0; j < 4; j++)
                if (edit.io.zones[i] & (1 << j))
                    led(g, left + 23 * j, 895, green);
        }
    if (!view)
        for (auto n : x.split)
            if (n)
                led(g, keyBounds[n - 21][0], 929, 0xffffbc5d);
}

static String kindName(int kind) {
    if (kind == 255)
        return "Extern";
    static const char *names[] = {"-",     "B3",     "Vox",    "Farf", "Pipe 1", "Pipe 2", "Bass",
                                  "Piano", "Sample", "Analog", "FM-H", "FM-I",   "Wave"};
    return names[jlimit(0, 12, kind)];
}
String artistSplits() {
    StringArray notes;
    for (auto n : p.artistPanel().split)
        if (n)
            notes.add(MidiMessage::getMidiNoteName(n, true, true, 4));
    return notes.isEmpty() ? String("Off") : notes.joinIntoString("/");
}
#include "stage_mixer.h"
void paintStage(Graphics &g) {
    const bool ready = p.programReady() && generation == p.generation;
    int scene = p.scene.load(), mask = ready ? p.layers[scene].load() : 0;
    g.fillAll(Colour(0xff1c1e23));
    auto path = p.artistPath();
    String bank = path.isEmpty()                     ? "Program"
                  : path.endsWithIgnoreCase(".init") ? "Init"
                                                     : File(path)
                                                           .getParentDirectory()
                                                           .getFileName()
                                                           .upToFirstOccurrenceOf(" Sound Bank", false, true)
                                                           .replace(" Signature", "");
    if (bankMode != BankMode::idle)
        bank = storeToLive ? "Live " + String(bankCursor + 1) : "Program " + bankAddress(bankCursor);
    else if (liveSlot >= 0 || bankSlot >= 0)
        bank = programAddress() + (liveSlot < 0 ? "   " + bank : String());
    label(g, {19, 12, 192, 30}, bank, 18, paper, Justification::centredLeft);
    cap(g, {222, 12, 99, 30}, scene ? "Scene II" : "Scene I", scene);
    for (int j = 0; j < 3; j++) {
        auto box = morphBox(j);
        int val = p.morph[j].load();
        g.setColour(Colour(0xff0e1318));
        g.fillRoundedRectangle(box, 4);
        g.setColour(Colour(0xff844032));
        g.fillRoundedRectangle(box.withWidth(box.getWidth() * val / 127.f), 4);
        label(g, box,
              String(j == 0   ? "Wheel"
                     : j == 1 ? "Aftertouch"
                              : "Ctrl Pedal") +
                  "   " + String(val),
              15, paper);
    }
    if (morphLocked()) {
        g.setColour(Colour(0x5086e6ff));
        g.fillRoundedRectangle(morphBox(assignMorph),4);
        g.setColour(Colour(0xff8deaff));
        g.drawRoundedRectangle(morphBox(assignMorph),4,2);
    }
    label(g, {775, 12, 258, 30},
          !ready                  ? p.currentPreset()
          : morphLocked() ? "MORPH LOCK    /    " + String(morphSources[assignMorph]) + "    /    Esc"
          : flashTop.isNotEmpty() ? flashTop + "    /    " + flashMid
          : bankMode == BankMode::store ? "STORE    /    " + storeName
          : bankMode != BankMode::idle ? "ORGANIZE    /    " + bankName(bankCursor)
          : latch                 ? String("SHIFT")
          : assignMorph >= 0      ? String("MORPH ASSIGN    /    ") + (assignMorph == 0   ? "Wheel"
                                                                       : assignMorph == 1 ? "Aftertouch"
                                                                                          : "Ctrl Pedal")
          : p.pedal               ? String("SUSTAIN")
                                  : String(partName[focused]) + "    /    " + fxSummary(),
          15, p.pedal ? green : grey);
    for (int i = 0; i < 2; ++i) {
        Graphics::ScopedSaveState state(g);
        g.beginTransparencyLayer(ready && (i ? canRedo() : canUndo()) ? 1.f : .42f);
        cap(g, historyBox(i), i ? "Redo" : "Undo", false);
        g.endTransparencyLayer();
    }
    paintBody(g, mask, ready);
    if (view == 1)
        g.drawImage(stage, 0, 424, 1200, 196, 100, 470, 3000, 490);
    else if (view == 0)
        paintDock(g, mask);
    if (view == 1) {
        paintScroll(g);
        auto marker = [&](int n) {
            if (n >= 21 && n <= 108) {
                float x = keyArea(n).getX();
                g.setColour(Colour(0xffffbd64));
                g.fillRoundedRectangle(x - 4, 428, 8, 5, 2);
            }
        };
        if (ready)
            for (auto n : p.artistPanel().split)
                marker(n);
    }
    paintPressedKeys(g);
    paintOctaves(g);
}
