// Inside Face. The user bank holds references to original Programs and
// independent, editable Ember snapshots. Never modify an artist directory.
using BankEntry = Piano::BankEntry;
static constexpr int bankSize = Piano::bankSize, bankCount = Piano::bankCount, bankCapacity = Piano::bankCapacity;
static File bankFile() { return Piano::bankFile(); }
std::vector<BankEntry> bankEntries;
int bankSlot = -1, bankCursor = 0, bankSource = -1;
bool memoryProtect = true, storeToLive = false;
enum class BankMode { idle, store, organize, swap, move };
BankMode bankMode = BankMode::idle;
String bankVersion, storeName, storeCategory;
Piano::Preview lastPreview = Piano::Preview::off;
void previewDestination() {
    if (bankMode != BankMode::store)
        return;
    if (storeToLive)
        p.previewLive(bankCursor);
    else
        p.previewProgram(bankEntries[bankCursor].patch);
}

static String bankAddress(int pos) {
    return String::charToString('A' + pos / bankSize) + ":" + String(1 + pos / 8 % 8) + String(1 + pos % 8);
}
String bankName(int pos) const {
    return isPositiveAndBelow(pos, (int)bankEntries.size()) ? bankEntries[pos].patch.name : String{};
}
String programAddress() const {
    if (liveSlot >= 0)
        return "LIVE " + String(liveSlot.load() + 1);
    if (bankSlot >= 0)
        return bankAddress(bankSlot);
    return currentIsInit() ? "INIT" : "PROGRAM";
}
void locateProgram() {
    auto path = p.artistPath();
    if (path.isEmpty()) {
        bankSlot = -1;
        return;
    }
    if (bankEntries.empty()) {
        // An ordinary Init launch does not need to enumerate installed artists.
        if (currentIsInit() && !bankFile().existsAsFile())
            return;
        if (!refreshBanks())
            return;
    }
    if (liveSlot >= 0)
        return;
    const auto title = p.currentPreset();
    auto matches = [&](int i) {
        const auto &s = bankEntries[i].patch;
        return s.path == path && s.name == title;
    };
    const int hint = p.bankHint.load();
    if (isPositiveAndBelow(hint, bankCapacity) && matches(hint)) {
        bankSlot = hint;
        return;
    }
    bankSlot = -1;
    if (p.isInit(File(path)) && title == File(path).getFileNameWithoutExtension())
        return; // A fresh Init is independent of a previously stored copy.
    // Prefer a factory source to a user copy with the same title.
    for (int i = 0; i < bankCapacity; ++i) {
        if (matches(i)) {
            bankSlot = i;
            if (bankEntries[i].patch.data.isEmpty())
                break;
        }
    }
}
bool refreshBanks() {
    if (p.readBanks(bankEntries, memoryProtect, bankVersion))
        return true;
    p.stopPreview();
    bankMode = BankMode::idle;
    bankEntries.clear();
    bankSlot = -1;
    flash("PROGRAM BANKS", "Invalid library", "File left unchanged");
    return false;
}
bool ensureBanks() {
    return !bankEntries.empty() || refreshBanks();
}
bool saveBanks() {
    const auto file = bankFile();
    InterProcessLock lock("EmberStageProgramBanks");
    InterProcessLock::ScopedLockType guard(lock);
    auto fail = [&](String message) {
        p.stopPreview();
        bankMode = BankMode::idle;
        if (refreshBanks()) {
            locateProgram();
            flash("PROGRAM BANKS", message, "Please try again");
        }
        return false;
    };
    if (!guard.isLocked() || file == File{} || file.getParentDirectory().createDirectory().failed())
        return fail("Cannot write");
    // A second DAW instance may have organized its banks while this view
    // was open. Reject stale edits instead of overwriting the newer file.
    if (file.existsAsFile() || bankVersion.isNotEmpty()) {
        auto old = file.getSize() <= 32 * 1024 * 1024 ? XmlDocument::parse(file) : nullptr;
        if (!old || bankVersion.isEmpty() || old->getStringAttribute("revision") != bankVersion)
            return fail("Library changed");
    }
    XmlElement xml("EmberBanks");
    const auto revisionId = Uuid().toString();
    xml.setAttribute("revision", revisionId);
    xml.setAttribute("format", 1);
    xml.setAttribute("protect", memoryProtect);
    for (int i = 0; i < bankCapacity; ++i) {
        auto &entry = bankEntries[i];
        auto &s = entry.patch;
        if (s.name.isEmpty())
            continue;
        auto *node = xml.createNewChildElement("Program");
        node->setAttribute("slot", i);
        node->setAttribute("name", s.name);
        node->setAttribute("category", entry.category);
        node->setAttribute("source", File(s.path).getRelativePathFrom(p.artistFolder()));
        if (!s.data.isEmpty()) {
            auto state = AudioProcessor::getXmlFromBinary(s.data.getData(), (int)s.data.getSize());
            if (!state || !state->hasAttribute("artistPanel") || state->getBoolAttribute("loading"))
                return fail("Invalid Program");
            state->setAttribute("preset", s.name);
            state->setAttribute("presetIndex", -1);
            node->addChildElement(state.release());
        }
    }
    TemporaryFile temp(file);
    if (!xml.writeTo(temp.getFile()) || temp.getFile().getSize() > 32 * 1024 * 1024 ||
        !temp.overwriteTargetFileWithTemporary())
        return fail("Cannot write");
    bankVersion = revisionId;
    return true;
}
void setMemoryProtect(bool on) {
    if (!ensureBanks())
        return;
    memoryProtect = on;
    if (saveBanks())
        flash("MEMORY PROTECT", on ? "On" : "Off", "Program banks A-H");
}
void loadProgramAt(int bank, int slot) {
    if (!isPositiveAndBelow(bank, bankCount) || !isPositiveAndBelow(slot, bankSize) || !ensureBanks())
        return;
    p.stopPreview();
    bankMode = BankMode::idle;
    int pos = bank * bankSize + slot;
    const auto &s = bankEntries[pos].patch;
    if (s.name.isEmpty())
        return flash(bankAddress(pos), "Empty slot", "Choose another number");
    flashTop.clear();
    auto result = s.data.isEmpty() ? p.openArtist(File(s.path), nullptr, {}, {}, -1, false, -1, pos)
                                   : p.recallProgram(s, -1, pos);
    if (result.failed())
        return presetResult(result);
    p.localProgram(pos);
    bankSlot = pos; // Rapid encoder turns advance from the pending location.
}
void navigateProgram(int id, int delta) {
    if (id >= 146 && liveSlot >= 0)
        return selectLive(id - 146);
    if (!ensureBanks())
        return;
    if (!p.busy())
        locateProgram();
    int start = jmax(0, bankSlot);
    if (id >= 146) {
        if (numberMode && numberPage < 0) {
            numberPage = id - 146;
            return flash("NUM PAD", String(numberPage + 1) + " _", "Enter program 1-8");
        }
        int page = numberMode ? numberPage : start / 8 % 8;
        numberPage = -1;
        return loadProgramAt(start / bankSize, page * 8 + id - 146);
    }
    numberPage = -1;
    // Skip unpopulated locations during normal browsing, but expose every
    // slot during Store and Organize. Keep the button column across pages.
    int step = id == 141 ? 1 : shifted ? 64 : 8;
    int direction = (id == 141 ? delta < 0 : id == 142) ? -1 : 1;
    int pos = bankSlot < 0 ? (direction > 0 ? -step : 0) : bankSlot;
    int turns = id == 141 ? jlimit(1, bankCapacity, std::abs(delta)) : 1;
    while (turns--) {
        int next = -1;
        for (int j = 0; j < bankCapacity / step && next < 0; ++j) {
            pos = (pos + direction * step + bankCapacity) % bankCapacity;
            for (int k = 0; k < step; ++k) {
                int candidate = pos / step * step + (pos + k) % step;
                if (bankName(candidate).isNotEmpty()) {
                    next = candidate;
                    break;
                }
            }
        }
        if (next < 0)
            return useToolbar(id == 142 || delta < 0 ? 4 : 6);
        pos = next;
    }
    loadProgramAt(pos / bankSize, pos % bankSize);
}
void beginBankMode(BankMode mode) {
    if (p.busy() || !p.programReady())
        return flash("PROGRAM BANKS", "Still loading");
    if (!refreshBanks())
        return;
    locateProgram();
    exitProgramUI();
    bankMode = mode;
    bankCursor = jmax(0, bankSlot);
    bankSource = -1;
    storeToLive = false;
    storeName = p.captureProgram().name;
    storeCategory = bankSlot >= 0 ? bankEntries[bankSlot].category : String("User");
    flashTop.clear();
    previewDestination();
    repaint();
}
void storeAsDialog() {
    auto *alert = new AlertWindow("Store Program As", "Choose a name and category, then select a destination.",
                                 MessageBoxIconType::NoIcon, this);
    alert->addTextEditor("name", p.captureProgram().name, "Name");
    alert->getTextEditor("name")->setInputRestrictions(32);
    alert->addComboBox("category", {"User", "Piano", "Organ", "EP", "Synth", "Bass", "Lead",
                                   "Pad", "Strings", "Brass", "Split", "Layer", "FX", "Other"}, "Category");
    alert->addButton("Choose slot", 1, KeyPress(KeyPress::returnKey));
    alert->addButton("Cancel", 0, KeyPress(KeyPress::escapeKey));
    alert->enterModalState(true, ModalCallbackFunction::create(
        [self = Component::SafePointer<Face>(this), alert, gen = generation](int result) {
            if (!self || !result || gen != self->p.generation)
                return;
            auto name = alert->getTextEditorContents("name").trim();
            if (name.isEmpty())
                return self->flash("STORE AS", "Name required");
            self->beginBankMode(BankMode::store);
            self->storeName = name;
            self->storeCategory = alert->getComboBoxComponent("category")->getText();
        }), true);
}
void commitStore() {
    if (p.busy() || !p.programReady())
        return flash("STORE", "Still loading");
    if (!storeToLive && memoryProtect)
        return flash("MEMORY PROTECT", "On", "Settings to unlock");
    auto s = p.captureProgram();
    if (s.path.isEmpty() || s.data.isEmpty() || storeName.isEmpty())
        return flash("STORE", "Invalid Program");
    s.name = storeName;
    p.stopPreview();
    if (storeToLive) {
        bankMode = BankMode::idle;
        return storeLive(bankCursor, s);
    }
    bankEntries[bankCursor] = {s, storeCategory};
    if (saveBanks()) {
        p.renameStoredProgram(storeName, bankCursor);
        bankSlot = bankCursor;
        bankMode = BankMode::idle;
        flash("STORED  " + bankAddress(bankSlot), storeName, storeCategory);
    }
}
void organizeBanks() {
    if (memoryProtect)
        return flash("MEMORY PROTECT", "On", "Settings to unlock");
    auto first = bankEntries.begin();
    int a = bankSource, b = bankCursor, selectedSlot = bankSlot;
    if (bankMode == BankMode::swap) {
        std::swap(bankEntries[a], bankEntries[b]);
        if (selectedSlot == b)
            selectedSlot = a;
        else if (selectedSlot == a)
            selectedSlot = b;
    } else {
        if (a < b)
            std::rotate(first + a, first + a + 1, first + b + 1);
        else
            std::rotate(first + b, first + a, first + a + 1);
        if (selectedSlot == a)
            selectedSlot = b;
        else if (selectedSlot >= jmin(a, b) && selectedSlot <= jmax(a, b))
            selectedSlot += a < b ? -1 : 1;
    }
    if (saveBanks()) {
        bankSlot = selectedSlot;
        p.bankHint = selectedSlot;
        bankMode = BankMode::organize;
    }
}
void bankAction(int id, int delta) {
    flashTop.clear();
    const int count = storeToLive ? 8 : bankCapacity;
    if (id == 141 || id == 142 || id == 143) {
        int step = shifted ? bankSize : 8;
        int d = id == 141 ? delta : id == 142 ? -step : step;
        bankCursor = (bankCursor + d % count + count) % count;
    } else if (bankMode == BankMode::store) {
        if (id == 137)
            return commitStore();
        if (id == 144) {
            storeToLive = !storeToLive;
            bankCursor = storeToLive ? jmax(0, liveSlot.load()) : jmax(0, bankSlot);
        } else if (id >= 146 && id <= 153)
            bankCursor = bankCursor / 8 * 8 + id - 146;
    } else if (id == 146 || id == 147) {
        if (bankMode == BankMode::organize) {
            if (bankName(bankCursor).isEmpty())
                return flash("ORGANIZE", "Empty slot");
            bankSource = bankCursor;
            bankMode = id == 146 ? BankMode::swap : BankMode::move;
        } else if (id == 146)
            organizeBanks();
        else {
            bankCursor = bankSource;
            bankMode = BankMode::organize;
        }
    }
    previewDestination();
}
void paintBankMode(Graphics &g) {
    String address = storeToLive ? "LIVE " + String(bankCursor + 1) : bankAddress(bankCursor);
    String name = storeToLive ? p.liveName(bankCursor) : bankName(bankCursor);
    if (name.isEmpty())
        name = "[Empty]";
    if (bankMode == BankMode::store) {
        auto status = p.previewState.load();
        String prompt = !storeToLive && memoryProtect ? "Memory Protect On" : "Store OK   Shift Exit";
        if (status == Piano::Preview::loading)
            prompt = "Loading preview...";
        if (status == Piano::Preview::failed)
            prompt = "Preview unavailable";
        return displayOLED(g, false, "STORE TO  " + address, name, prompt);
    }
    if (bankMode == BankMode::organize)
        return displayOLED(g, false, "ORGANIZE  " + address, name, "1 Swap   2 Move");
    String action = bankMode == BankMode::swap ? "SWAP  " : "MOVE  ";
    displayOLED(g, false, action + bankAddress(bankSource) + " > " + address, name, "1 OK   2 Undo");
}
