// Included inside Face. The library owns its hit regions and painting. Only
// the text input delegates editing, IME and clipboard handling to JUCE.
#include "stage_layers.h"
struct Library : Component, private Timer {
    Face &face;
    enum Page { artists, banks, initial, pianos, samples, organ, parts };
    Page page = artists;
    int target = -1, gen = 0;
    struct Entry {
        String name, group, code, search;
        File file;
        int index;
        bool loaded;
    };
    std::vector<Entry> items;
    std::vector<int> hits, counts;
    StringArray groups;
    int group = 0, choice = -1;
    bool alphabetical = false, categories = false;
    String loadedName, filteredText;
    bool initProgram = false;
    struct Search : TextEditor {
        Library &owner;
        explicit Search(Library &o) : owner(o) {
            setPopupMenuEnabled(false);
            setScrollbarsShown(false);
            setBorder({0, 0, 0, 0});
            setIndents(0, 0);
            setJustification(Justification::centredLeft);
            setFont(FontOptions("Bahnschrift", 17, Font::plain));
            setColour(textColourId, Colour(0xfff2f3f5));
            setColour(highlightColourId, Colour(0xff944532));
            setColour(CaretComponent::caretColourId, Colour(0xffff896e));
            setInputRestrictions(100);
            setOpaque(false);
            onTextChange = [this] {
                if (owner.filteredText != getText())
                    owner.filter();
            };
        }
        void paint(Graphics &) override {}
        void paintOverChildren(Graphics &) override {}
        bool keyPressed(const KeyPress &k) override { return owner.navigate(k) || TextEditor::keyPressed(k); }
        void focusGained(FocusChangeType c) override {
            TextEditor::focusGained(c);
            owner.repaint();
        }
        void focusLost(FocusChangeType c) override {
            TextEditor::focusLost(c);
            owner.repaint();
        }
    } search;
    explicit Library(Face &f) : face(f), search(*this) {
        setWantsKeyboardFocus(true);
        addAndMakeVisible(search);
        search.setBounds(680, 128, 360, 34);
        setSize(1200, 672);
        setMouseClickGrabsKeyboardFocus(false);
    }
#include "stage_layer_browser.h"
    bool programs() const { return page <= initial; }
    bool oneShotAvailable() const { return page == samples && target == 2 && initProgram; }
    static constexpr int rowH = 34, top = 208, rows = 10, bottom = top + rowH * rows;
    static constexpr int accent = 0xffff795b, soft = 0xffaab3bf, line = 0xff343940;
    using Box = Rectangle<float>;
    static Box frame() { return {96, 56, 1008, 552}; }
    static Box findBox() { return {642, 127, 438, 36}; }
    static Box closeBox() { return {1050, 68, 32, 32}; }
    static Box loadBox() { return {930, 560, 150, 36}; }
    static Box folderOK() { return {695, 385, 156, 36}; }
    static Box folderCancel() { return {568, 385, 115, 36}; }
    File pendingFolder;
    bool folderTab() const { return page == artists || page == initial || page == pianos || page == samples; }
    void folderPrompt(File folder) {
        pendingFolder = folder;
        search.setVisible(folder == File{});
        if (isShowing() && folder != File{})
            grabKeyboardFocus();
        hover = -1;
        repaint();
    }
    void pickFolder() {
        auto root = face.p.libraryPaths().root;
        face.browser = std::make_unique<FileChooser>(
            "Choose the Ember Stage library folder",
            root.isDirectory() ? root : File::getSpecialLocation(File::userDocumentsDirectory));
        face.browser->launchAsync(FileBrowserComponent::openMode | FileBrowserComponent::canSelectDirectories,
            [self = Component::SafePointer<Library>(this)](const FileChooser &fc) {
                if (!self || !self->isVisible() || fc.getResult() == File{})
                    return;
                auto dir = fc.getResult();
                if (!SoundLibrary::valid(dir) && SoundLibrary::valid(dir.getParentDirectory()))
                    dir = dir.getParentDirectory();
                if (!SoundLibrary::valid(dir))
                    return self->face.presetResult(Result::fail(
                        "Choose the folder containing Piano Library, Sample Library 4 or Artist Programs."));
                self->folderPrompt(dir);
            });
    }
    void confirmFolder() {
        auto result = face.p.chooseLibrary(pendingFolder);
        folderPrompt({});
        if (result.failed())
            return face.presetResult(result);
        face.indexedPrograms.clear();
        face.bankEntries.clear();
        face.bankSlot = -1;
        if (face.view == settingsView && face.settingsTab == systemTab)
            face.refreshBanks();
        populate(artists);
    }
    static Box tab(int i) { return {294.f + i * 114, 59, 114, 53}; }
    static Box option(int i) { return {118.f + i * 114, 127, 110, 36}; }
    static Box row(bool left, int i) {
        return {left ? 105.f : 375.f, float(top + i * rowH), left ? 246.f : 708.f, float(rowH)};
    }
    int start[2]{}, hover = -1, dragList = -1;
    float grip = 0;
    int count(int col) const { return col ? (int)hits.size() : groups.size(); }
    int limit(int col) const { return jmax(0, count(col) - rows); }
    Box track(int col) const { return {col ? 1086.f : 353.f, float(top), 12, float(rows * rowH)}; }
    Box thumb(int col) const {
        auto t = track(col);
        float h = jmax(28.f, t.getHeight() * rows / jmax(rows, count(col)));
        return t.withY(top + (t.getHeight() - h) * start[col] / jmax(1, limit(col)))
            .withHeight(h)
            .reduced(3, 0);
    }
    void scroll(int col, int n) {
        start[col] = jlimit(0, limit(col), n);
        hover = -1;
        repaint();
    }
    void reveal() {
        if (choice >= 0)
            scroll(1, jlimit(choice - rows + 1, choice, start[1]));
    }
    void filter() {
        filteredText = search.getText();
        if (page == parts && storing && !items.empty() && !hits.empty()) {
            confirmSlot = -1;
            notice.clear();
            repaint();
            return;
        }
        if (page == parts && !storing)
            cancelAudition();
        auto terms = StringArray::fromTokens(
            (page == parts && storing ? String() : filteredText).trim().toLowerCase(), " \t", "");
        terms.removeEmptyStrings();
        counts.assign(groups.size(), 0);
        hits.clear();
        choice = -1;
        for (int i = 0; i < (int)items.size(); ++i) {
            const auto &e = items[i];
            if (!std::all_of(terms.begin(), terms.end(),
                             [&](const String &t) { return e.search.contains(t); }))
                continue;
            int g = groups.indexOf(e.group);
            ++counts[0];
            if (g > 0)
                ++counts[g];
            if (group && group != g)
                continue;
            if (e.loaded)
                choice = (int)hits.size();
            hits.push_back(i);
        }
        if (choice < 0 && !hits.empty())
            choice = 0;
        scroll(1, choice - rows / 2);
    }
    void populate(Page next, int layer = -1) {
        cancelAudition();
        storing = false;
        face.syncEditor();
        gen = face.generation;
        page = next;
        target = layer;
        search.setText({}, false);
        items.clear();
        group = start[0] = 0;
        dragList = -1;
        groups.clear();
        groups.add(programs() ? "All programs" : page == organ ? "All registrations" : "All sounds");
        auto &p = face.p;
        auto path = p.artistPath();
        initProgram = path.isNotEmpty() && p.isInit(File(path));
        if (!programs())
            loadedName = face.soundName(layer);
        auto add = [&](String name, String folder, String code, File file, int index, bool current) {
            groups.addIfNotAlreadyThere(folder);
            items.push_back(
                {name, folder, code,
                 (name + " " + folder + " " + code + " " + file.getFileNameWithoutExtension()).toLowerCase(),
                 file, index, current});
        };
        if (page == artists) {
            for (auto &f : face.programFiles(true)) {
                auto artist = f.getParentDirectory()
                                  .getFileName()
                                  .upToFirstOccurrenceOf(" Sound Bank", false, true)
                                  .replace(" Signature", "");
                add(f.getFileNameWithoutExtension(), artist, "NS4P", f, -1,
                    f.getFullPathName() == path && p.currentPreset() == f.getFileNameWithoutExtension());
            }
        } else if (page == banks) {
            if (face.bankMode == BankMode::idle ? face.refreshBanks() : face.ensureBanks()) {
                face.locateProgram();
                for (int i = 0; i < bankCapacity; ++i) {
                    auto name = face.bankName(i);
                    if (name.isEmpty())
                        continue;
                    String section = categories ? face.bankEntries[i].category
                                                : "Bank " + String::charToString('A' + i / bankSize);
                    add(name, section.isEmpty() ? String("Other") : section, bankAddress(i), {}, i,
                        face.bankSlot == i && face.liveSlot < 0);
                }
            }
        } else if (page == initial) {
            auto file = p.initProgram();
            add(p.hasInit() ? "White Grand M" : "Drawbar Tine", "New Program", "INIT", file, -1,
                file.getFullPathName() == path && p.presetIndex < 0 && face.bankSlot < 0);
            for (int i = 0; i < Piano::comboCount; ++i)
                add(Piano::combinations[i], "Use current sounds", "COMBI", {}, i, p.presetIndex == i);
        } else if (page == organ) {
            String current;
            for (int j = 0; j < 9; ++j)
                current += String(layer == 3 ? p.bars[j].load() : face.editRead(99 * 8 + 32 + 19 * j, 4));
            loadedName = current;
            for (auto s : {"888000000", "888800000", "888000008", "808000000", "008400000", "888888888"})
                add(s, "Drawbars", "ORGAN", {}, -1, current == s);
        } else {
            const auto current = face.pianoFile(layer);
            const auto root = p.library(page == pianos ? 0 : 2);
            if (root != File{} && root.isDirectory()) {
                auto files =
                    root.findChildFiles(File::findFiles, true, page == pianos ? "*.npno" : "*.nsmp4");
                for (auto &f : files) {
                    auto stem = f.getFileNameWithoutExtension();
                    auto code = stem.upToFirstOccurrenceOf(" - ", false, false);
                    if (code == stem || code.length() > 8)
                        code = page == pianos ? "NPNO" : "NSMP4";
                    add(synSampleName(stem), f.getParentDirectory().getFileName(), code, f, -1,
                        current == f && (page == pianos || (!face.editRead(layerBits[layer], 1) &&
                                                            !face.editRead(layerBits[layer] + 80, 1))));
                }
            }
        }
        if (page != initial && page != organ) {
            auto all = groups[0];
            groups.remove(0);
            groups.sortNatural();
            groups.insert(0, all);
            std::stable_sort(items.begin(), items.end(), [&](const Entry &a, const Entry &b) {
                if (page == banks && !alphabetical)
                    return a.index < b.index;
                int c = a.name.compareNatural(b.name);
                return c ? c < 0 : a.group.compareNatural(b.group) < 0;
            });
        }
        filter();
    }
    void open(Page next, int layer = -1) {
        populate(next, layer);
        setVisible(true);
        toFront(false);
        if (isShowing())
            search.grabKeyboardFocus();
    }
    void close() {
        folderPrompt({});
        cancelAudition();
        setVisible(false);
        dragList = hover = -1;
    }
    bool valid() const { return programs() || (face.p.programReady() && gen == face.p.generation); }
    void apply() {
        if (filteredText != search.getText())
            filter();
        if (choice < 0 || choice >= (int)hits.size())
            return;
        if (!valid()) {
            close();
            return face.flash("PROGRAM CHANGED", "Reopen library");
        }
        auto &p = face.p;
        auto entry = items[hits[choice]];
        if (page == parts) {
            if (storing)
                return storePart(entry.index);
            return choosePart(false);
        }
        if ((page == initial && entry.index >= 0) && !p.programReady())
            return;
        close();
        face.syncEditor();
        if (!valid())
            return;
        face.recorded = false;
        if (page == banks)
            return face.loadProgramAt(entry.index / bankSize, entry.index % bankSize);
        if (programs()) {
            face.bankSlot = -1;
            if (entry.index >= 0)
                p.selectPreset(entry.index);
            else
                face.presetResult(p.openArtist(entry.file));
        } else if (page == organ) {
            face.focusLayer(target);
            face.activateLayer(target);
            face.rememberLayer(p.scene.load());
            p.layers[p.scene.load()].fetch_or(1 << target);
            for (int j = 0; j < 9; ++j)
                face.barWrite(j, entry.name[j] - '0');
            face.flash(partName[target], entry.name);
            face.commitPatch();
        } else if (entry.file.existsAsFile())
            face.chooseSound(target, entry.file);
        else
            face.flash("FILE NOT FOUND", entry.name);
    }
    bool navigate(const KeyPress &k) {
        if (pendingFolder != File{}) {
            if (k == KeyPress::escapeKey)
                folderPrompt({});
            else if (k == KeyPress::returnKey)
                confirmFolder();
            return true;
        }
        if (k == KeyPress::escapeKey) {
            close();
            return true;
        }
        if (k == KeyPress::returnKey) {
            apply();
            return true;
        }
        int delta = k == KeyPress::upKey         ? -1
                    : k == KeyPress::downKey     ? 1
                    : k == KeyPress::pageUpKey   ? -rows
                    : k == KeyPress::pageDownKey ? rows
                                                 : 0;
        if (!delta)
            return false;
        if (!hits.empty()) {
            choice = jlimit(0, (int)hits.size() - 1, choice + delta);
            reveal();
            partSelectionChanged();
        }
        return true;
    }
    bool keyPressed(const KeyPress &k) override { return navigate(k); }
    enum Action {
        none = -1,
        dismiss,
        load,
        find,
        clear,
        browse,
        save,
        storeAs,
        organise,
        byName,
        byCategory,
        shot,
        partLibrary,
        storeSection,
        openSection,
        locateFolder,
        applyFolder,
        cancelFolder,
        downloads,
        firstTarget = 20,
        firstTab = 30,
        firstGroup = 40,
        firstItem = 50
    };
    static Box footer(int i) { return {118.f + i * 122, 561, 114, 34}; }
    int layersHere() const {
        return page == parts     ? (section == 0   ? 1
                                    : section == 1 ? 3
                                                   : 4)
               : programs()      ? 0
               : page == samples ? 3
                                 : 2;
    }
    int layerAt(int i) const { return page == samples ? (i == 0 ? 2 : i + 4) : page == organ ? 3 + i : i; }
    int hit(Point<float> pt) const {
        if (pendingFolder != File{})
            return folderOK().contains(pt) ? applyFolder : folderCancel().contains(pt) ? cancelFolder : none;
        if (folderTab() && footer(2).contains(pt))
            return locateFolder;
        if (folderTab() && footer(3).contains(pt))
            return downloads;
        if (!frame().contains(pt) || closeBox().contains(pt))
            return dismiss;
        if (loadBox().contains(pt))
            return load;
        if (findBox().contains(pt))
            return pt.x >= 1044 && !search.isEmpty() ? clear : find;
        for (int i = 0; i < (page == parts ? 3 : 6); ++i)
            if (tab(i).contains(pt))
                return firstTab + i;
        for (int i = 0; i < layersHere(); ++i)
            if (option(i).contains(pt))
                return firstTarget + i;
        if (oneShotAvailable() && option(3).contains(pt))
            return shot;
        if (page == banks) {
            if (option(0).contains(pt))
                return byName;
            if (option(1).contains(pt))
                return byCategory;
            if (footer(2).contains(pt))
                return storeAs;
            if (footer(3).contains(pt))
                return organise;
        }
        if (page == parts) {
            if (footer(0).contains(pt))
                return partLibrary;
            if (footer(1).contains(pt))
                return storeSection;
            if (!storing && footer(2).contains(pt))
                return openSection;
        } else if (!programs() && footer(1).contains(pt))
            return partLibrary;
        if (footer(0).contains(pt) && page != organ)
            return browse;
        if (footer(1).contains(pt) && programs())
            return save;
        for (int i = 0; i < rows; ++i) {
            if (start[0] + i < count(0) && row(true, i).contains(pt))
                return firstGroup + i;
            if (start[1] + i < count(1) && row(false, i).contains(pt))
                return firstItem + i;
        }
        return none;
    }
    void mouseMove(const MouseEvent &e) override {
        int h = hit(e.position);
        if (hover != h) {
            hover = h;
            setMouseCursor(h == none ? MouseCursor::NormalCursor : MouseCursor::PointingHandCursor);
            repaint();
        }
    }
    void mouseExit(const MouseEvent &) override {
        hover = none;
        repaint();
    }
    void mouseDown(const MouseEvent &e) override {
        if (toolbar(2).contains(e.position))
            return face.useToolbar(2);
        if (pendingFolder != File{}) {
            if (hit(e.position) == applyFolder)
                return confirmFolder();
            if (hit(e.position) == cancelFolder)
                folderPrompt({});
            return;
        }
        for (int col : {0, 1})
            if (limit(col) && track(col).contains(e.position)) {
                dragList = col;
                auto t = thumb(col);
                grip = t.expanded(3, 0).contains(e.position) ? e.position.y - t.getY() : t.getHeight() * .5f;
                return mouseDrag(e);
            }
        int id = hit(e.position);
        if (id == locateFolder)
            return pickFolder();
        if (id == downloads) {
            auto app = File::getSpecialLocation(File::globalApplicationsDirectory)
                           .getChildFile("Ember Stage/Ember Library.exe");
            if (app.existsAsFile() && app.startAsProcess(page == samples ? "samples" : programs() && page != initial
                                                                                       ? "banks" : "pianos"))
                return;
            const String site = "https://www.nordkeyboards.com/sounds/";
            URL(site + (page == samples ? "sample-library/" : page == artists ? "signature-sound-banks/"
                                                                              : "piano-library/")).launchInDefaultBrowser();
            return;
        }
        if (id == dismiss)
            return close();
        if (isShowing())
            search.grabKeyboardFocus();
        if (id == clear) {
            search.setText({}, false);
            return filter();
        }
        if (id == load)
            return apply();
        if (id >= firstItem) {
            choice = start[1] + id - firstItem;
            if (e.getNumberOfClicks() == 2 && !(page == parts && storing))
                return apply();
            partSelectionChanged();
            return repaint();
        }
        if (id >= firstGroup) {
            group = start[0] + id - firstGroup;
            if (page == parts && storing) {
                cancelAudition();
                hits.clear();
            }
            return filter();
        }
        if (id == openSection && valid())
            return face.browseSectionFile();
        if (id == partLibrary && valid()) {
            if (page == parts)
                return populate(section == 0   ? organ
                                : section == 1 ? pianos
                                               : samples,
                                target < 0 ? face.selected(sectionParts[section][0]) : target);
            int sec = page == organ ? 0 : page == pianos ? 1 : 2;
            return openParts(sec, sec ? target : -1, false);
        }
        if (id == storeSection && valid())
            return openParts(section, target, !storing);
        if (id >= firstTab) {
            if (page == parts)
                return openParts(id - firstTab, -1, storing);
            auto next = Page(id - firstTab);
            if (page == next || (next > initial && (!valid() || !face.p.programReady())))
                return;
            return populate(next, next <= initial  ? -1
                                  : next == pianos ? face.pnoLayer
                                  : next == organ  ? 3 + face.orgLayer
                                                   : face.synUI());
        }
        if (id >= firstTarget && valid()) {
            if (page == parts)
                return openParts(
                    section, id == firstTarget ? -1 : sectionParts[section][id - firstTarget - 1], storing);
            target = layerAt(id - firstTarget);
            if (page == organ)
                return populate(page, target);
            auto current = face.pianoFile(target);
            loadedName = face.soundName(target);
            for (auto &item : items)
                item.loaded =
                    item.file == current && (page == pianos || (!face.editRead(layerBits[target], 1) &&
                                                                !face.editRead(layerBits[target] + 80, 1)));
            return repaint();
        }
        if (id == shot && valid()) {
            face.recorded = false;
            constexpr int bit = 516 * 8 + 347;
            face.writeField(bit, 1, !face.editRead(bit, 1));
            face.commitPatch();
            return repaint();
        }
        if (id == byName || id == byCategory) {
            if (id == byName)
                alphabetical = !alphabetical;
            else
                categories = !categories;
            auto query = search.getText();
            populate(page);
            search.setText(query, false);
            return filter();
        }
        if (id == browse || id == save) {
            close();
            if (programs())
                return face.presetBrowser(id == save);
            if (valid())
                face.browseSound(target, gen);
        }
        if ((id == storeAs || id == organise) && face.p.programReady()) {
            close();
            if (id == storeAs)
                return face.storeAsDialog();
            face.beginBankMode(BankMode::organize);
        }
    }
    void mouseDrag(const MouseEvent &e) override {
        if (dragList >= 0) {
            float travel = track(dragList).getHeight() - thumb(dragList).getHeight();
            if (travel > 0)
                scroll(dragList, roundToInt((e.position.y - top - grip) * limit(dragList) / travel));
        }
    }
    void mouseUp(const MouseEvent &) override { dragList = -1; }
    void mouseWheelMove(const MouseEvent &e, const MouseWheelDetails &d) override {
        if (!d.deltaY || pendingFolder != File{})
            return;
        int col = e.position.x >= 370;
        scroll(col, start[col] - (d.deltaY > 0 ? 1 : -1) * jmax(1, roundToInt(std::abs(d.deltaY) * 10)));
    }
    void paint(Graphics &g) override {
        auto ink = [&](int rgb) { g.setColour(Colour((uint32)rgb)); };
        auto txt = [&](Box r, String s, float size, int rgb, int align = Justification::centredLeft) {
            ink(rgb);
            g.setFont(FontOptions("Bahnschrift", size, Font::plain));
            g.drawText(s, r, Justification(align), true);
        };
        auto rule = [&](int y) {
            ink(line);
            g.fillRect(97, y, 1006, 1);
        };
        auto button = [&](Box r, int id, String name, bool lit = false) {
            ink(lit ? 0xff54352f : hover == id ? 0xff41474f : 0xff2a2f35);
            g.fillRoundedRectangle(r, 5);
            ink(lit ? 0xff9b5644 : 0xff444a52);
            g.drawRoundedRectangle(r.reduced(.5f), 5, 1);
            txt(r, name, 15, lit ? 0xffffa08a : paper, Justification::centred);
        };
        auto cross = [&](float x, float y, float d, int id) {
            ink(hover == id ? accent : soft);
            g.drawLine(x - d, y - d, x + d, y + d, 1.8f);
            g.drawLine(x - d, y + d, x + d, y - d, 1.8f);
        };
        // Keep the global Panic button visible and usable while auditioning.
        g.excludeClipRegion(toolbar(2).expanded(1).toNearestInt());
        g.fillAll(Colour(0xa2080a0d));
        ink(0x47000000);
        g.fillRoundedRectangle(frame().expanded(6).translated(0, 6), 14);
        ink(0xff181b20);
        g.fillRoundedRectangle(frame(), 10);
        ink(0xff23272d);
        g.fillRoundedRectangle(frame().withHeight(56), 10);
        g.fillRect(97, 96, 1006, 16);
        ink(0xff555960);
        g.drawRoundedRectangle(frame().reduced(.5f), 10, 1);
        ink(accent);
        for (int j = 0; j < 3; ++j)
            g.drawLine(120.f + 7 * j, 94, 125.f + 7 * j, 74, 4);
        txt({150, 60, 142, 51}, page == parts ? (storing ? "STORE" : "PRESETS") : "LIBRARY", 21, paper);
        rule(112);
        const char *names[] = {"Artists", "Banks", "Init", "Piano", "Samples", "Organ"};
        for (int i = 0; i < (page == parts ? 3 : 6); ++i) {
            auto r = tab(i);
            bool activeTab = page == parts ? i == section : i == page;
            if (hover == firstTab + i) {
                ink(0xff30343a);
                g.fillRect(r);
            }
            txt(r, page == parts ? sectionTitle[i] : names[i], 17, activeTab ? paper : soft,
                Justification::centred);
            if (activeTab) {
                ink(accent);
                g.fillRect(r.reduced(13, 0).withTop(109));
            }
        }
        cross(1066, 85, 6, dismiss);
        if (page == parts)
            txt({654, 60, 374, 51},
                storing      ? "SAVE TO USER BANK"
                : target < 0 ? "ENTIRE SECTION"
                             : "SINGLE LAYER",
                15, soft, Justification::centredRight);
        if (page == banks) {
            button(option(0), byName, alphabetical ? "Order   A-Z" : "Order   Slot", alphabetical);
            button(option(1), byCategory, categories ? "By category" : "By bank", categories);
        } else if (programs()) {
            txt({119, 127, 84, 36}, "CURRENT", 13, soft);
            txt({205, 127, 410, 36}, face.p.currentPreset(), 18, paper);
        } else {
            for (int i = 0; i < layersHere(); ++i) {
                if (page == parts) {
                    int to = i ? sectionParts[section][i - 1] : -1;
                    button(option(i), firstTarget + i, to < 0 ? "Section" : partName[to], target == to);
                } else
                    button(option(i), firstTarget + i, partName[layerAt(i)], target == layerAt(i));
            }
            if (oneShotAvailable())
                button(option(3), shot, "One Shot", face.editRead(516 * 8 + 347, 1));
        }
        ink(0xff101317);
        g.fillRoundedRectangle(findBox(), 6);
        ink(search.hasKeyboardFocus(true) ? 0xffbc7560 : 0xff414750);
        g.drawRoundedRectangle(findBox().reduced(.5f), 6, 1);
        ink(soft);
        if (page == parts && storing) {
            g.drawLine(655, 152, 669, 138, 3);
            g.drawLine(655, 154, 673, 154, 1);
        } else {
            g.drawEllipse(656, 137, 13, 13, 1.6f);
            g.drawLine(667, 148, 673, 154, 1.6f);
        }
        if (search.isEmpty())
            txt({684, 128, 350, 34},
                page == parts && storing ? "Name / Category"
                : page == artists        ? "Search programs or artists"
                : programs()             ? "Search programs"
                : page == organ          ? "Search drawbars"
                                         : "Search sounds or categories",
                16, 0xff89939e);
        else
            cross(1061, 145, 5, clear);
        rule(177);
        ink(0xff1e2228);
        g.fillRect(97, 178, 272, 370);
        ink(line);
        g.fillRect(369, 178, 1, 370);
        txt({121, 178, 215, 30},
            page == artists                    ? "ARTIST"
            : page == banks && !categories     ? "BANK"
            : page == initial || page == organ ? "TYPE"
                                               : "CATEGORY",
            13, soft);
        const float nameX = page == parts ? 509.f : 481.f;
        txt({395, 178, nameX - 405, 30},
            page == parts                 ? "SLOT / LAYERS"
            : page == banks               ? "SLOT"
            : programs() || page == organ ? "TYPE"
                                          : "ID",
            13, soft);
        txt({nameX, 178, 310, 30},
            String(page == parts   ? "PRESET"
                   : programs()    ? "PROGRAM"
                   : page == organ ? "REGISTRATION"
                                   : "SOUND") +
                "    /    " + String(count(1)),
            13, soft);
        txt({839, 178, 220, 30},
            page == artists                ? "ARTIST"
            : page == organ                ? "DRAWBARS"
            : page == initial              ? "SOURCE"
            : page == banks && !categories ? "BANK"
                                           : "CATEGORY",
            13, soft);
        for (int i = 0; i < rows; ++i) {
            int k = start[0] + i;
            if (k < count(0)) {
                auto r = row(true, i);
                if (k == group || hover == firstGroup + i) {
                    ink(k == group ? 0xff393c42 : 0xff2d3138);
                    g.fillRoundedRectangle(r.reduced(0, 1), 4);
                }
                txt(r.reduced(16, 0).withTrimmedRight(37), groups[k], 16,
                    k == group  ? paper
                    : counts[k] ? 0xffc0c7d0
                                : 0xff7c8691);
                txt(r.reduced(12, 0), String(counts[k]), 14,
                    k == group  ? accent
                    : counts[k] ? soft
                                : 0xff7c8691,
                    Justification::centredRight);
            }
            k = start[1] + i;
            if (k >= count(1))
                continue;
            auto r = row(false, i);
            auto &entry = items[hits[k]];
            const bool selected = k == choice;
            if (selected || hover == firstItem + i || i % 2) {
                ink(selected ? 0xff50312c : hover == firstItem + i ? 0xff30353c : 0xff1d2126);
                g.fillRoundedRectangle(r.reduced(0, 1), 4);
            }
            if (selected) {
                ink(accent);
                g.fillRoundedRectangle(r.withWidth(3).reduced(0, 3), 1.5f);
            }
            if (entry.loaded) {
                ink(green);
                g.fillEllipse(383.f, r.getCentreY() - 3, 6, 6);
            }
            txt(r.withX(395).withWidth(nameX - 403), entry.code, 14, selected ? 0xffffa68f : soft);
            txt(r.withX(nameX).withWidth(826 - nameX), entry.name, 17, paper);
            if (page != organ)
                txt(r.withX(839).withWidth(235), entry.group, 15, selected ? 0xffffc7b9 : soft);
            else {
                for (int j = 0; j < 9; ++j) {
                    int h = 2 + 2 * (entry.name[j] - '0');
                    ink(j < 2 ? 0xffbc8761 : j == 3 || j == 4 || j == 7 ? 0xff89919c : paper);
                    g.fillRoundedRectangle(839.f + 12 * j, r.getCentreY() + 9 - h, 9, (float)h, 1.f);
                }
            }
        }
        if (hits.empty()) {
            txt({378, 325, 710, 38},
                items.empty() ? (page == parts ? "No presets" : "No sounds in this section") : "No matches", 22,
                paper, Justification::centred);
            txt({378, 360, 710, 34},
                items.empty() ? (page == parts ? "Store your first preset from the current Program."
                                               : folderTab() ? "Use Set folder... below to locate your sound library."
                                                             : "Choose another section or open a file.")
                              : "Try another category or clear the search.",
                16, soft, Justification::centred);
        }
        for (int col : {0, 1})
            if (limit(col)) {
                ink(0xff555e69);
                g.fillRoundedRectangle(thumb(col), 3);
            }
        rule(bottom);
        if (page == parts) {
            button(footer(0), partLibrary, section == 0 ? "Drawbars" : section == 1 ? "Pianos" : "Samples");
            button(footer(1), storeSection, storing ? "Back" : "Store as...", storing);
            if (!storing)
                button(footer(2), openSection, "Open file...");
            txt({488, 560, 416, 36}, partStatus(), 16, notice.isEmpty() ? soft : accent,
                Justification::centredRight);
        } else {
            if (page != organ)
                button(footer(0), browse, "Open file...");
            if (!programs())
                button(footer(1), partLibrary, "Presets");
        }
        if (programs())
            button(footer(1), save, "Save as...");
        if (page == banks) {
            button(footer(2), storeAs, "Store as...");
            button(footer(3), organise, "Organize...");
        }
        if (folderTab()) {
            button(footer(2), locateFolder, "Set folder...", face.p.libraryPaths().root == File{});
            button(footer(3), downloads, "Downloads");
        }
        float x = page == banks || folderTab() ? 614.f : 384.f;
        if (choice >= 0 && !programs() && page != parts) {
            const auto &selected = items[hits[choice]];
            auto full = selected.file == File{} ? selected.name : selected.file.getFileNameWithoutExtension();
            txt({x, 557, 904 - x, 20}, full, 15, paper, Justification::centredRight);
            txt({x, 578, 904 - x, 19}, "Current    /    " + (loadedName == "-" ? "Empty" : loadedName), 14,
                soft, Justification::centredRight);
        } else if (folderTab()) {
            auto root = face.p.libraryPaths().root;
            txt({x, 557, 904 - x, 20}, root == File{} ? String("Library folder not set") : root.getFullPathName(),
                15, root == File{} ? accent : paper, Justification::centredRight);
            txt({x, 578, 904 - x, 19}, page == initial ? "Loading replaces current edits"
                                        : "Double-click or press Enter to load", 14, soft, Justification::centredRight);
        } else if (programs())
            txt({x, 560, 904 - x, 36},
                page == initial ? "Loading replaces current edits" : "Double-click or press Enter to load",
                15, soft, Justification::centredRight);
        ink(choice < 0 ? 0xff33373c : hover == load ? 0xffff9377 : accent);
        g.fillRoundedRectangle(loadBox(), 5);
        txt(loadBox(),
            page == parts && storing      ? String(confirmSlot >= 0 ? "Replace" : "Store preset")
            : page == parts && target < 0 ? String("Load section")
            : programs()                  ? String("Load program")
                                          : "Load " + String(partName[target]),
            16, choice < 0 ? soft : 0xff210e09, Justification::centred);
        if (pendingFolder != File{}) {
            ink(0xbb080a0d);
            g.fillRect(frame());
            ink(0xff23272d);
            g.fillRoundedRectangle(325, 222, 550, 222, 9);
            txt({349, 239, 502, 30}, "Set library folder", 21, paper);
            txt({349, 277, 502, 26}, pendingFolder.getFullPathName(), 16, accent);
            txt({349, 310, 502, 25}, "New instances and the standalone app will use this folder.", 15, paper);
            bool change = face.p.libraryPaths().root != pendingFolder;
            txt({349, 335, 502, 25}, change ? "This instance will load Init and replace current edits."
                                             : "Refresh the list without changing the current sound.", 15, soft);
            button(folderCancel(), cancelFolder, "Cancel");
            button(folderOK(), applyFolder, change ? "Set & load Init" : "Save & refresh", true);
        }
    }
};
Library libraryView{*this};
void resized() override {
    auto scale = AffineTransform::scale(getWidth() / 1200.f, getHeight() / 672.f);
    libraryView.setTransform(scale);
    panelDisplay.setTransform(scale);
}
void browseSound(int target, int gen) {
    bool sample = isSyn(target);
    auto folder = p.library(sample ? 2 : 0);
    browser = std::make_unique<FileChooser>(
        sample ? "Load sample" : "Load piano",
        folder.isDirectory() ? folder : File::getSpecialLocation(File::userDocumentsDirectory),
        sample ? "*.nsmp4" : "*.npno");
    browser->launchAsync(FileBrowserComponent::openMode | FileBrowserComponent::canSelectFiles,
                         [self = Component::SafePointer<Face>(this), target, gen](const FileChooser &fc) {
                             if (!self || !self->p.programReady() || self->p.generation != gen ||
                                 fc.getResult() == File{})
                                 return;
                             self->syncEditor();
                             self->recorded = false;
                             self->chooseSound(target, fc.getResult());
                         });
}
