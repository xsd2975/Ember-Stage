// Included inside Library. References in lists never own the underlying files.
StringArray pendingPaths;
int pendingTarget = -1, pendingGeneration = -1, storageMode = 0;
enum { inactive, storage, actions, listEditor, bankEditor, visibility };
int dialog = inactive, destination = -1;
static constexpr int actionsId = 9800;
TextEditor listName;
String feedback;
static Box dialogRow(int i) { return {300, 259.f + i * 50, 600, 43}; }
static Box listMode(int i) { return {300.f + i * 203, 362, 194, 38}; }
static Box okBox() { return {738, 461, 162, 36}; }
static Box backBox() { return {610, 461, 116, 36}; }
Box actionBox() const { return footer(page == banks || folderTab() ? 4 : page == user ? 3 : 2); }
bool showActions() const {
    return programs() && !face.importing && !inspector.isVisible() && isPositiveAndBelow(choice, count(1));
}
void resetDialog() {
    dialog = inactive;
    feedback.clear();
    listName.setVisible(false);
    pendingPaths.clear();
    search.setVisible(true);
    hover = -1;
    repaint();
}
void askStorage(const StringArray &paths, int layer) {
    resetDialog();
    open(manager);
    pendingPaths = paths;
    pendingTarget = layer;
    pendingGeneration = face.p.generation.load();
    storageMode = 0;
    dialog = storage;
    search.setVisible(false);
    if (isShowing()) grabKeyboardFocus();
    repaint();
}
void confirmStorage() {
    if (dialog != storage || pendingPaths.isEmpty()) return;
    auto paths = pendingPaths;
    resetDialog();
    face.startImport(paths, pendingTarget, false, storageMode, pendingGeneration);
}
static String modeLabel(const File &dir) {
    auto id = dir.getFileName();
    return id.startsWith("@=L-") ? "Linked" : id.startsWith("@=M-") ? "Moved" : "Copied";
}
static File originalFile(const Entry &e) {
    if (!indexedFile(e.file) || e.file.getSize() > 131072) return e.file;
    auto row = StringArray::fromTokens(e.file.loadFileAsString(), "\t", "");
    if (row.size() != 6 || row[0] != "EmberLink1") return e.file;
    if (File::isAbsolutePath(row[5])) return File(row[5]);
    auto src = e.file.getSiblingFile(row[5]);
    return src.isAChildOf(e.file.getParentDirectory()) ? src : e.file;
}
void addCollections(const String &current) {
    for (auto &[name, keys] : face.catalog.lists) {
        auto label = "My / " + name;
        groups.addIfNotAlreadyThere(label);
        for (auto &key : keys) {
            Entry e{"Unavailable program", label, "Missing", {}, {}, -1, key == current, key};
            auto found = std::find_if(items.begin(), items.end(), [&](auto &v) {
                return v.key == key && (v.file != File{} || key.startsWith("bank:"));
            });
            if (found != items.end()) e = *found;
            else if (key.startsWith("file:") && File::isAbsolutePath(key.substring(5))) {
                e.file = File(key.substring(5));
                e.name = e.file.getFileNameWithoutExtension();
                if (e.file.existsAsFile()) e.code = "USER";
            } else if (key.startsWith("artist:")) {
                e.file = face.p.artistFolder().getChildFile(key.substring(7));
                if (!e.file.isAChildOf(face.p.artistFolder())) continue;
                e.name = importName(e.file);
                if (face.p.isInit(e.file) || librarySize(e.file)) e.code = "NS4P";
            } else if (key.startsWith("combo:")) {
                e.index = key.substring(6).getIntValue();
                if (isPositiveAndBelow(e.index, Piano::comboCount)) {
                    e.code = "COMBI";
                    e.name = Piano::combinations[e.index];
                }
            }
            e.group = label;
            e.search = (e.search + " " + e.name + " " + label).toLowerCase();
            items.push_back(e);
        }
    }
}
void openActions() {
    if (!showActions()) return;
    dialog = actions;
    feedback.clear();
    search.setVisible(false);
    if (isShowing()) grabKeyboardFocus();
    repaint();
}
bool bankEligible(const Entry &e) const {
    return e.key.startsWith("artist:") && e.file.existsAsFile() && e.file.hasFileExtension("ns4p") &&
           !e.detail.startsWith("Missing ") && librarySize(e.file) == 868;
}
bool canHide(const Entry &e) const { return page == manager && e.collection != File{}; }
void selectFree(int step) {
    for (int i = 0; i < bankCapacity; ++i) {
        destination = (destination + bankCapacity + step) % bankCapacity;
        if (face.bankName(destination).isEmpty()) return;
    }
    destination = -1;
}
void editList() {
    dialog = listEditor;
    storageMode = 1;
    listName.setBounds(dialogRow(0).reduced(1).toNearestInt());
    listName.setPopupMenuEnabled(false);
    listName.setInputRestrictions(36);
    listName.setColour(TextEditor::backgroundColourId, Colour(0xff171a1e));
    listName.setColour(TextEditor::textColourId, Colours::white);
    listName.setColour(TextEditor::focusedOutlineColourId, Colour((uint32)accent));
    listName.setFont(FontOptions("Bahnschrift", 18.f, Font::plain));
    listName.setIndents(12, 10);
    listName.setTextToShowWhenEmpty("Type a collection name", Colour((uint32)soft));
    listName.setText({}, false);
    listName.onEscapeKey = [this] { resetDialog(); };
    listName.onReturnKey = [this] { dialogClick(9); };
    addAndMakeVisible(listName);
    if (isShowing()) listName.grabKeyboardFocus();
    repaint();
}
int dialogHit(Point<float> pt) const {
    if (dialog == listEditor)
        for (int i = 0; i < 3; ++i)
            if (listMode(i).contains(pt)) return 10 + i;
    if (backBox().contains(pt)) return 8;
    if (dialog != actions && okBox().contains(pt)) return 9;
    for (int i = 0; i < 4; ++i)
        if (dialogRow(i).contains(pt)) return 1 + i;
    return 0;
}
String movableList(const Entry &e) const {
    if (page == favorites) return "Favorites";
    if (page == user && e.key.startsWith("file:")) return "User";
    return page == banks && e.group.startsWith("My / ") ? e.group : String{};
}
bool copyable(const Entry &e) const {
    return bankEligible(e) || (e.key.startsWith("file:") && e.file.existsAsFile() && e.file.hasFileExtension("emberpreset"));
}
// Make an independent program, retaining shared instrument dependencies.
File duplicateProgram(const Entry &e) {
    if (!copyable(e)) return {};
    auto parent = face.p.artistFolder();
    if (parent == File{}) return {};
    auto dir = parent.getChildFile("@=C-" + Uuid().toString());
    auto dest = dir.getChildFile(e.file.getFileName());
    if (dir.createDirectory().failed()) return {};
    if (e.key.startsWith("file:")) {
        if (e.file.copyFileTo(dest)) return dest;
    } else {
        uint8 bytes[868]{};
        auto manifest = dir.getChildFile("import.tsv");
        auto instruments = e.file.getSiblingFile("instruments.tsv");
        auto row = "Program\tCOPY\t" + e.name.replaceCharacters("\t\r\n", "   ") + "\t" +
                   dest.getFileName() + "\tIndependent program\t\n";
        if (em_link_read(e.file.getFullPathName().toRawUTF8(), bytes, sizeof(bytes)) == sizeof(bytes) &&
            dest.replaceWithData(bytes, sizeof(bytes)) &&
            (!instruments.existsAsFile() || instruments.copyFileTo(dir.getChildFile("instruments.tsv"))) &&
            manifest.replaceWithText("Personal copies\n" + row)) return dest;
    }
    dir.deleteRecursively();
    return {};
}
void dialogClick(int id) {
    if (id == 8) return resetDialog();
    if (!id) return;
    if (dialog == storage) {
        if (id == 9) return confirmStorage();
        if (id <= 3) storageMode = id - 1;
        return repaint();
    }
    if (!showActions()) return resetDialog();
    auto e = items[hits[choice]];
    auto marker = canHide(e) ? e.collection.getChildFile("hidden") : File{};
    auto &lists = face.catalog.lists;
    auto changeList = [&](String name, bool remove) {
        if (name.isEmpty()) { feedback = "Enter a collection name"; return repaint(); }
        String key = e.key;
        File copy;
        if (!remove && storageMode == 0) {
            copy = duplicateProgram(e);
            if (copy == File{}) { feedback = "Cannot copy this program"; return repaint(); }
            key = copy.hasFileExtension("emberpreset") ? face.userKey(copy) : face.artistKey(copy);
        }
        auto result = face.catalog.change(remove ? PresetCatalog::excludeKey : PresetCatalog::includeKey, key, name,
                                          !remove && storageMode == 2 ? movableList(e) : String{});
        if (result.failed() && copy != File{}) copy.getParentDirectory().deleteRecursively();
        if (result.failed()) { feedback = result.getErrorMessage(); return repaint(); }
        resetDialog();
        populate(banks);
        group = jmax(0, groups.indexOf("My / " + name));
        scroll(0, group - 1);
        filter();
        repaint();
    };
    if (dialog == actions) {
        if (id == 1 && e.file != File{}) return originalFile(e).revealToUser();
        if (id == 2 && e.key.isNotEmpty()) return editList();
        if (id == 3 && bankEligible(e)) {
            if (!face.refreshBanks()) feedback = "Could not read banks";
            else if (face.memoryProtect) feedback = "Turn off Memory Protect to write a bank";
            else {
                destination = -1;
                selectFree(1);
                if (destination < 0) feedback = "No empty slots";
                else dialog = bankEditor;
            }
        }
        if (id == 4 && e.group.startsWith("My / ")) return changeList(e.group.substring(5), true);
        if (id == 4 && canHide(e)) {
            dialog = visibility;
            int refs = 0;
            auto prefix = "artist:" + e.collection.getFileName() + "/";
            for (auto &key : face.catalog.stars) refs += key.startsWith(prefix);
            for (auto &[name, entries] : lists)
                for (auto &key : entries) refs += key.startsWith(prefix);
            if (face.refreshBanks())
                for (auto &b : face.bankEntries)
                    if (b.patch.path.isNotEmpty() && File(b.patch.path).isAChildOf(e.collection)) ++refs;
            feedback = String(refs) + " bank, favorite and collection references. Audio remains available to projects.";
        }
    } else if (dialog == visibility && id == 9 && canHide(e)) {
        if (marker.existsAsFile() ? !marker.deleteFile() : !marker.replaceWithText("Hidden")) {
            feedback = "Cannot change this source";
        } else {
            face.localPianos.clear();
            face.synBanks.clear();
            resetDialog();
            return populate(manager);
        }
    } else if (dialog == listEditor) {
        auto name = listName.getText().trim();
        if (id == 9) return changeList(name, false);
        if (id >= 10 && id <= 12) {
            if (id == 10 && !copyable(e)) return;
            if (id == 12 && movableList(e).isEmpty()) return;
            storageMode = id - 10;
            feedback.clear();
        }
        if (id == 2 && !lists.empty()) {
            auto it = lists.find(name);
            if (it == lists.end() || ++it == lists.end()) it = lists.begin();
            listName.setText(it->first, false);
            listName.selectAll();
        }
    } else if (dialog == bankEditor) {
        if (id == 1 || id == 2) selectFree(id == 1 ? -1 : 1);
        if (id == 9 && destination >= 0 && bankEligible(e)) {
            if (!face.refreshBanks() || face.memoryProtect || !face.bankName(destination).isEmpty())
                feedback = "Bank changed or protected. Reopen this dialog.";
            else {
                auto &b = face.bankEntries[destination];
                b = {};
                b.patch.name = e.name;
                b.patch.path = e.file.getFullPathName();
                b.category = "User";
                if (!face.saveBanks()) feedback = "Could not save this slot";
                else {
                    resetDialog();
                    populate(banks);
                    for (int i = 0; i < count(1); ++i)
                        if (items[hits[i]].file == File{} && items[hits[i]].index == destination) { choice = i; break; }
                    reveal();
                }
            }
        }
    }
    repaint();
}
template<class Ink, class Text, class Button>
void paintDialog(Graphics &g, Ink ink, Text txt, Button button) {
    ink(0xc5090b0e);
    g.fillRect(frame());
    ink(0xff23272d);
    g.fillRoundedRectangle(276, 154, 648, 366, 9);
    const auto white = 0xffebeef2;
    String title, subtitle, note = feedback, confirm;
    auto optionRow = [&](int i, String name, String hint, bool active = false) {
        auto box = dialogRow(i);
        ink(active ? 0xff53332d : hover == i + 1 ? 0xff393f47 : 0xff2c3138);
        g.fillRoundedRectangle(box, 4);
        txt(box.reduced(14, 0).removeFromLeft(170), name, 17, active ? accent : white);
        txt(box.reduced(14, 0).withTrimmedLeft(170), hint, 15, soft);
    };
    if (dialog == storage) {
        title = "Add to library";
        subtitle = pendingPaths.size() == 1 ? pendingPaths[0] : String(pendingPaths.size()) + " files or folders";
        optionRow(0, "Copy", "Save playable files in the library. Keep originals.", storageMode == 0);
        optionRow(1, "Link in place", "Index only. The original path must stay available.", storageMode == 1);
        optionRow(2, "Move", "Store originals in the library and remove from source.", storageMode == 2);
        note = storageMode == 2 ? "Verified originals will be sent to the Recycle Bin." : "Programs and instruments appear in their matching lists.";
        confirm = storageMode == 2 ? "Move files" : storageMode == 1 ? "Create links" : "Copy files";
    } else if (showActions()) {
        auto &e = items[hits[choice]];
        title = e.name;
        subtitle = (e.collection != File{} ? modeLabel(e.collection) + "    /    " : String{}) +
                   (e.file == File{} ? e.group : originalFile(e).getFullPathName());
        if (dialog == actions) {
            if (e.file != File{}) optionRow(0, "Show in Explorer", "Locate the source file");
            if (e.key.isNotEmpty()) optionRow(1, "Add to collection", "Organize by reference in Banks");
            if (bankEligible(e)) optionRow(2, "Copy to Bank", "Assign a program to an empty MIDI slot");
            if (canHide(e)) optionRow(3, e.collection.getChildFile("hidden").existsAsFile() ? "Restore source" : "Hide source", "Keep files and existing references");
            else if (e.group.startsWith("My / ")) optionRow(3, "Remove from list", e.group);
        } else if (dialog == visibility) {
            title = importTitle(rowsForImport(e.collection.getChildFile("import.tsv"))[0]);
            confirm = e.collection.getChildFile("hidden").existsAsFile() ? "Restore source" : "Hide source";
            txt(dialogRow(0), "This affects all entries from this source across instrument and bank lists.", 17, white);
            txt(dialogRow(1), "Library Manager keeps the source and its dependencies for later use.", 16, soft);
            txt(dialogRow(2), feedback, 15, accent);
            note.clear();
        } else if (dialog == listEditor) {
            title = "Add to collection";
            subtitle = e.name;
            if (!face.catalog.lists.empty()) optionRow(1, "Next collection", "Cycle through existing names");
            const char *modes[] = {"Copy program", "Link in place", "Move entry"};
            for (int i = 0; i < 3; ++i) {
                if ((i == 0 && !copyable(e)) || (i == 2 && movableList(e).isEmpty()))
                    txt(listMode(i), modes[i], 15, 0xff747b85, Justification::centred);
                else button(listMode(i), i + 10, modes[i], storageMode == i);
            }
            if (note.isEmpty())
                note = storageMode == 0 ? "Independent preset. Samples stay shared." : storageMode == 2 ?
                    "Remove entry from " + movableList(e) : movableList(e).isEmpty() ?
                    "Read-only source. Add a reference without moving files." : "Keep the original entry and share this program.";
            confirm = storageMode == 0 ? "Copy" : storageMode == 1 ? "Add link" : "Move entry";
        } else if (dialog == bankEditor) {
            title = "Copy to Bank    /    " + bankAddress(destination);
            subtitle = e.name;
            optionRow(0, "Previous slot", "Only empty slots are shown");
            optionRow(1, "Next slot", "Samples and source files remain shared");
            confirm = "Copy to slot";
        }
    }
    txt({300, 174, 600, 34}, title, 25, white);
    txt({300, 213, 600, 27}, subtitle, 15, soft);
    if (note.isNotEmpty()) txt({300, 419, 600, 34}, note, 15, accent);
    button(backBox(), 8, dialog == actions ? "Close" : "Cancel");
    if (confirm.isNotEmpty()) button(okBox(), 9, confirm, true);
}
