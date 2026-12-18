#include "hud.h"

#include <algorithm>
#include <map>
#include <mutex>

namespace ffxii::hud {
namespace {

std::mutex g_mu;
std::map<std::string, std::vector<Item>> g_layers;
std::vector<Item> g_transient;
constexpr size_t kMaxTransient = 128, kMaxLayer = 256;

bool Expired(const Item& i, std::chrono::steady_clock::time_point now) {
  return i.ttl > 0 && std::chrono::duration<float>(now - i.born).count() >= i.ttl;
}

}  // namespace

void SetLayer(const std::string& key, std::vector<Item> items) {
  if (items.size() > kMaxLayer) items.resize(kMaxLayer);
  const auto now = std::chrono::steady_clock::now();
  for (auto& i : items) i.born = now;
  std::lock_guard<std::mutex> lock(g_mu);
  if (items.empty()) g_layers.erase(key);
  else g_layers[key] = std::move(items);
}

void ClearPrefix(const std::string& prefix) {
  std::lock_guard<std::mutex> lock(g_mu);
  for (auto it = g_layers.begin(); it != g_layers.end();)
    it = it->first.compare(0, prefix.size(), prefix) == 0 ? g_layers.erase(it) : std::next(it);
}

void Add(Item item) {
  item.born = std::chrono::steady_clock::now();
  if (item.ttl <= 0) item.ttl = 1;
  std::lock_guard<std::mutex> lock(g_mu);
  if (g_transient.size() >= kMaxTransient) g_transient.erase(g_transient.begin());
  g_transient.push_back(std::move(item));
}

std::vector<Item> Snapshot() {
  const auto now = std::chrono::steady_clock::now();
  std::lock_guard<std::mutex> lock(g_mu);
  std::erase_if(g_transient, [&](const Item& i) { return Expired(i, now); });
  std::vector<Item> out;
  for (const auto& [_, items] : g_layers)
    for (const auto& i : items)
      if (!Expired(i, now)) out.push_back(i);
  out.insert(out.end(), g_transient.begin(), g_transient.end());
  return out;
}

bool Empty() {
  std::lock_guard<std::mutex> lock(g_mu);
  return g_layers.empty() && g_transient.empty();
}

}  // namespace ffxii::hud
