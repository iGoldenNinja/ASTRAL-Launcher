// ASTRAL inventory adapter. Adapted from Maxello1/kerosene-stash-bag, MIT,
// revision b42c6a33862ec29fd633df182429d9eb7421698a. See notices/Stash-Bag-LICENSE.
// Inventory reads and game-owned, validated add requests. No file or code edits.
#pragma once
#include "nativecaller.h"
#include <array>
#include <cstddef>
#include <map>
namespace stash {
constexpr uint32_t kGameBuild = 0x6AF783D4;
constexpr uint32_t kImageSize = 0x0B06D000;
constexpr uint64_t kPlayerPed = 0x6471F11FF69D8A77;
constexpr uint64_t kPersistentCharacterFromPed = 0xC2AFEF69CD5E1C47;
constexpr uint64_t kCharacterHash = 0xE14D40F7F7B2B95D;
constexpr uint64_t kInventoryFromPed = 0x5C09919CEC2DCB5D;
constexpr uint64_t kGuidFromItem = 0xE7A37576779202C1;
constexpr uint64_t kGetItem = 0x3B546F7668FF1710;
constexpr uint64_t kGetChild = 0xD4C7C4BB3265B7A0;
constexpr uint32_t kJason = 0x072B3FF4;
constexpr uint32_t kLucia = 0xD058819F;
constexpr uint32_t kCharacterItem = 0x4F31C2D3;
constexpr uint32_t kJasonSlot = 0xD07C7F8D;
constexpr uint32_t kLuciaSlot = 0xDEA71BFA;
constexpr uint32_t kCarriedBags = 0xADD53A2D;
constexpr uint32_t kCarriedBagsSlot = 0x5E21B84F;
constexpr uint32_t kBagSlot = 0x2A0DE6F6;
constexpr uint32_t kLootSlot = 0xE2F17C38;

constexpr uint32_t satchel=0x0F8B3AA4;
constexpr uint32_t t5=0xFAEF2A6A, t4=0x4D394EFD, t3=0x0E75D177;
constexpr uint32_t t2=0x20B875FC, t1=0x38AA25DF;
inline bool isBill(uint32_t what){ return what==t5 || what==t4 || what==t3 || what==t2 || what==t1; }
struct Guid {
    std::array<uint32_t, 4> words{};
    bool operator==(const Guid& other) const { return words == other.words; }
    bool valid() const { return !(words == std::array<uint32_t, 4>{}); }
};

// Script inventory record. Keep the extra buffer space used by Kerosene's own reads.
struct alignas(16) Item {
    Guid guid;
    uint32_t type{};
    Guid parent;
    uint32_t slot{};
    uint8_t worn{};
    uint8_t reserved[7]{};
    int64_t quantity{};
    uint32_t children{};
    uint8_t expired{};
    uint8_t tail[67]{};
};
static_assert(sizeof(Item) == 128);
static_assert(offsetof(Item, quantity) == 0x30 && offsetof(Item, children) == 0x38);


struct Bag {
    int inventory{-1};
    Ped ped{};
    uint32_t actor{};
    alignas(16) Guid carrier{}, guid{};
    uint32_t type{};
    bool worn=false;
    uint32_t bagSlot=kBagSlot;
    uint32_t vehicleType=0;
    Guid vehicle{};
    std::map<uint32_t,Guid> otherBags;
    std::map<uint32_t, int64_t> quantities;
    bool emptySlot() const { return carrier.valid() && !guid.valid() && !type; }
    bool sameCarrier(const Bag& b) const { return b.carrier==carrier && b.inventory==inventory && b.ped==ped && b.actor==actor && b.bagSlot==bagSlot && b.vehicleType==vehicleType && b.vehicle==vehicle && b.otherBags==otherBags; }
    bool sameBag(const Bag& b) const { return sameCarrier(b) && guid==b.guid && type==b.type; }
    bool unchanged(const Bag& b) const { return sameBag(b) && quantities==b.quantities; }
    int64_t count(uint32_t id) const {
        auto it=quantities.find(id);
        return it==quantities.end()?0:it->second;
    }
};
const char* readContents(Bag& bag, const Item& container) {
    bag.guid = container.guid;
    bag.type = container.type;
    bag.worn=!!container.worn;
    bag.quantities.clear();
    if (container.children > 64) return "Unexpected stash bag layout";

    for (unsigned index = 0; index < container.children; ++index) {
        Item loot{};
        if (!vh::invoke<bool>(kGetChild, bag.inventory, &bag.guid, index, &loot)
            || !loot.guid.valid() || !(loot.parent == bag.guid) || loot.slot != kLootSlot
            || !loot.type || loot.type == UINT32_MAX || loot.expired || loot.children
            || loot.quantity <= 0 || loot.quantity > 1'000'000) {
            return "Unexpected stash bag contents";
        }
        bag.quantities[loot.type] += loot.quantity;
    }
    return nullptr;
}

const char* readBag(Bag& bag) {
    bag=Bag{};
    if (getGameVersion() != kGameBuild) return "Needs Xbox game build 1.0.2.1";
    for (const uint64_t id : {kPlayerPed, kPersistentCharacterFromPed, kCharacterHash, kInventoryFromPed,
                              kGuidFromItem, kGetItem, kGetChild}) {
        if (!nativeExists(id)) return "Inventory API unavailable";
    }

    const Ped ped = vh::invoke<Ped>(kPlayerPed);
    if (!(ped.a | ped.b)) return "Player unavailable";
    const Entity record = vh::invoke<Entity>(kPersistentCharacterFromPed, ped);
    if (!(record.a | record.b)) return "Story character unavailable";
    const auto character = vh::invoke<uint32_t>(kCharacterHash, record);
    if (character != kJason && character != kLucia) return "Switch to Jason or Lucia first";
    const uint32_t characterSlot = character == kJason ? kJasonSlot : kLuciaSlot;
    bag.ped=ped;
    bag.actor=character;
    bag.inventory = vh::invoke<int>(kInventoryFromPed, ped);
    if (bag.inventory == -1) return "Player inventory unavailable";

    alignas(16) const Guid root{};
    alignas(16) Guid characterGuid{}, carrierGuid{};
    if (!vh::invoke<bool>(kGuidFromItem, bag.inventory, &root, kCharacterItem, characterSlot, &characterGuid)
        || !characterGuid.valid()) return "Story character inventory unavailable";
    if (!vh::invoke<bool>(kGuidFromItem, bag.inventory, &characterGuid, kCarriedBags, kCarriedBagsSlot, &carrierGuid)
        || !carrierGuid.valid()) return "No carried bag slot for this player";

    Item carrier{};
    if (!vh::invoke<bool>(kGetItem, bag.inventory, &carrierGuid, &carrier, false)
        || !(carrier.guid == carrierGuid) || !(carrier.parent == characterGuid)
        || carrier.type != kCarriedBags || carrier.slot != kCarriedBagsSlot || carrier.expired) {
        return "Carried bag slot could not be verified";
    }
    bag.carrier=carrierGuid;
    if (carrier.children == 0) return nullptr;
    if (carrier.children != 1) return "Carry exactly one bag to use this addon";

    Item equipped{};
    if (!vh::invoke<bool>(kGetChild, bag.inventory, &carrierGuid, 0, &equipped)
        || !equipped.guid.valid() || !(equipped.parent == carrierGuid)
        || !equipped.type || equipped.type==UINT32_MAX || equipped.slot != kBagSlot || equipped.quantity != 1 || equipped.expired) {
        return "Equipped stash bag could not be verified";
    }
    return readContents(bag, equipped);
}

// The build's add-item request takes a parent GUID and slot. The engine builds and submits
// its own inventory transaction, including its usual item and destination checks.
struct AddRequestFields {
    uint32_t reason{0xE4DF46D5};  // default
    uint32_t reserved[6]{};
    uint32_t item;
    int32_t quantity{};
    Guid parent;
    uint32_t slot{kLootSlot};
    uint32_t flags{};
    uint32_t options{};
    uintptr_t additionalData{};
};
static_assert(offsetof(AddRequestFields, quantity) == 0x20);
static_assert(offsetof(AddRequestFields, parent) == 0x24);
static_assert(offsetof(AddRequestFields, additionalData) == 0x40);

enum class SubmitResult { Queued, Refused, Unavailable, Fault };

// PengVIn has no compatible inventory request service. Never call the
// Windows-only storage adapter on Linux.
inline SubmitResult submitLoot(const Bag&,uint32_t,int32_t){return SubmitResult::Unavailable;}
}
