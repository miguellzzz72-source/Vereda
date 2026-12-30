//! IDs curtos e gerações, lembrados entre leituras. Só dados.
//!
//! O ID de um elemento é o mesmo enquanto ele existir e nunca passa a outro na
//! mesma janela. A geração é uma contagem única para todas as janelas: mesmo que o
//! sistema reaproveite o número de uma janela, a geração nunca volta atrás.

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hash, Hasher};

use vereda_domain::{ElementId, SnapshotGeneration, UiNode, WindowInfo};

/// Janelas lembradas; a menos usada sai primeiro.
const MAX_WINDOWS: usize = 64;
/// Acima disso, só os elementos do último retrato são lembrados.
const MAX_IDS: usize = 8_000;

/// Janela e processo: o número da janela sozinho é reaproveitado.
pub type WindowKey = (u64, u32);

struct Known<K> {
    /// A identidade que o sistema dá e, se ela se repetir, a posição entre os iguais.
    ids: HashMap<(K, u32), u32>,
    last_id: u32,
    digest: Option<u64>,
    generation: u64,
    used: u64,
}

impl<K> Default for Known<K> {
    fn default() -> Self {
        Self {
            ids: HashMap::new(),
            last_id: 0,
            digest: None,
            generation: 0,
            used: 0,
        }
    }
}

/// `K` é a identidade que o sistema dá a um elemento enquanto ele existe.
pub struct Registry<K> {
    windows: HashMap<WindowKey, Known<K>>,
    generation: u64,
    clock: u64,
    /// Chave sorteada por execução: uma página não consegue fabricar uma tela
    /// diferente com o mesmo resumo.
    hasher: RandomState,
    tabs: HashMap<(WindowKey, K), u64>,
    last_tab: u64,
}

impl<K> Default for Registry<K> {
    fn default() -> Self {
        Self {
            windows: HashMap::new(),
            generation: 0,
            clock: 0,
            hasher: RandomState::new(),
            tabs: HashMap::new(),
            last_tab: 0,
        }
    }
}

impl<K> std::fmt::Debug for Registry<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registry")
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

impl<K: Clone + Eq + Hash> Registry<K> {
    fn window(&mut self, key: WindowKey) -> &mut Known<K> {
        self.clock += 1;
        if self.windows.len() >= MAX_WINDOWS && !self.windows.contains_key(&key) {
            let oldest = self.windows.iter().min_by_key(|(_, known)| known.used);
            if let Some(oldest) = oldest.map(|(key, _)| *key) {
                self.windows.remove(&oldest);
            }
        }
        let known = self.windows.entry(key).or_default();
        known.used = self.clock;
        known
    }

    /// O número curto do elemento, novo ou já conhecido.
    pub fn id(&mut self, window: WindowKey, element: (K, u32)) -> Option<ElementId> {
        let known = self.window(window);
        let number = match known.ids.get(&element) {
            Some(number) => *number,
            None => {
                known.last_id = known.last_id.checked_add(1)?;
                known.ids.insert(element, known.last_id);
                known.last_id
            }
        };
        ElementId::new(number)
    }

    /// A mesma geração se nada mudou desde a última leitura; senão, uma nova.
    pub fn generation(
        &mut self,
        window: WindowKey,
        info: &WindowInfo,
        nodes: &[UiNode],
    ) -> SnapshotGeneration {
        let digest = self.digest(info, nodes);
        let next = self.generation + 1;
        let known = self.window(window);
        if known.digest == Some(digest) {
            return SnapshotGeneration(known.generation);
        }
        known.digest = Some(digest);
        known.generation = next;
        self.generation = next;
        SnapshotGeneration(next)
    }

    /// Esquece elementos que sumiram, se já são muitos.
    pub fn trim(&mut self, window: WindowKey, nodes: &[UiNode]) {
        let known = self.window(window);
        if known.ids.len() > MAX_IDS {
            known
                .ids
                .retain(|_, number| nodes.iter().any(|n| ElementId::new(*number) == Some(n.id)));
        }
    }

    /// O número da aba, novo ou já conhecido.
    pub fn tab(&mut self, window: WindowKey, element: K) -> u64 {
        let last = &mut self.last_tab;
        *self.tabs.entry((window, element)).or_insert_with(|| {
            *last += 1;
            *last
        })
    }

    /// A janela e a identidade da aba com este número.
    pub fn find_tab(&self, id: u64) -> Option<(WindowKey, K)> {
        let found = self.tabs.iter().find(|(_, known)| **known == id);
        found.map(|(key, _)| key.clone())
    }

    /// Só as abas que ainda existem; os números não voltam a ser usados.
    pub fn keep_tabs(&mut self, alive: &[u64]) {
        self.tabs.retain(|_, id| alive.contains(id));
    }

    /// Tudo o que o modelo enxerga entra no resumo.
    fn digest(&self, info: &WindowInfo, nodes: &[UiNode]) -> u64 {
        let mut hasher = self.hasher.build_hasher();
        let area = |b: &vereda_domain::Rect| (b.x, b.y, b.width, b.height);
        (&info.title, area(&info.bounds), info.minimized).hash(&mut hasher);
        nodes.len().hash(&mut hasher);
        for node in nodes {
            let state = node.state;
            (node.id, node.role as u8, &node.name, &node.value).hash(&mut hasher);
            area(&node.bounds).hash(&mut hasher);
            (state.enabled, state.focused, state.protected).hash(&mut hasher);
            (state.offscreen, state.checked).hash(&mut hasher);
            let capabilities: Vec<u8> = node.capabilities.iter().map(|c| *c as u8).collect();
            capabilities.hash(&mut hasher);
        }
        hasher.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vereda_domain::{Capability, ElementState, Rect, Role, WindowId, WindowIdentity};

    const A: WindowKey = (1, 10);
    const B: WindowKey = (1, 11);

    fn info() -> WindowInfo {
        WindowInfo {
            identity: WindowIdentity {
                id: WindowId(1),
                process_id: 10,
                process_name: "a.exe".into(),
            },
            title: "t".into(),
            bounds: Rect::new(0, 0, 9, 9),
            minimized: false,
        }
    }

    fn node() -> UiNode {
        UiNode {
            id: ElementId::new(1).unwrap(),
            role: Role::Button,
            name: "n".into(),
            value: None,
            bounds: Rect::new(0, 0, 1, 1),
            state: ElementState::default(),
            capabilities: vec![],
        }
    }

    #[test]
    fn id_e_estavel_e_nunca_passa_a_outro_elemento() {
        let mut registry = Registry::default();
        let first = registry.id(A, (vec![1], 0)).unwrap();
        let second = registry.id(A, (vec![2], 0)).unwrap();
        assert_ne!(first, second);
        assert_eq!(registry.id(A, (vec![1], 0)), Some(first));
        // Mesma identidade repetida na janela: elementos diferentes.
        assert_ne!(registry.id(A, (vec![1], 1)), Some(first));
        // Outra janela conta do começo.
        assert_eq!(registry.id(B, (vec![9], 0)), Some(first));
    }

    #[test]
    fn geracao_so_muda_quando_algo_visivel_muda() {
        let mut registry = Registry::<u8>::default();
        let first = registry.generation(A, &info(), &[node()]);
        assert_eq!(registry.generation(A, &info(), &[node()]), first);
        let mut last = first;
        let edits: [fn(&mut UiNode); 7] = [
            |n| n.name.push('x'),
            |n| n.value = Some(String::new()),
            |n| n.bounds.x += 1,
            |n| n.state.focused = true,
            |n| n.state.checked = Some(false),
            |n| n.capabilities.push(Capability::Press),
            |n| n.role = Role::Link,
        ];
        for edit in edits {
            let mut changed = node();
            edit(&mut changed);
            let next = registry.generation(A, &info(), &[changed]);
            assert!(next > last);
            last = next;
        }
        let mut retitled = info();
        retitled.title.push('x');
        assert!(registry.generation(A, &retitled, &[node()]) > last);
    }

    #[test]
    fn voltar_ao_conteudo_antigo_tambem_e_uma_mudanca() {
        let mut registry = Registry::<u8>::default();
        let first = registry.generation(A, &info(), &[node()]);
        let second = registry.generation(A, &info(), &[]);
        let third = registry.generation(A, &info(), &[node()]);
        assert!(first < second && second < third);
    }

    #[test]
    fn numero_de_janela_reaproveitado_nao_repete_geracao() {
        let mut registry = Registry::<u8>::default();
        let old = registry.generation(A, &info(), &[node()]);
        assert!(registry.generation(B, &info(), &[node()]) > old);
    }

    #[test]
    fn janela_esquecida_volta_com_geracao_maior() {
        let mut registry = Registry::<u8>::default();
        let old = registry.generation(A, &info(), &[node()]);
        for other in 0..100 {
            registry.generation((100 + other, 1), &info(), &[]);
        }
        assert!(registry.windows.len() <= MAX_WINDOWS);
        assert!(registry.generation(A, &info(), &[node()]) > old);
    }

    #[test]
    fn aba_guarda_o_numero_e_some_quando_fecha() {
        let mut registry = Registry::default();
        let (one, two) = (registry.tab(A, vec![1]), registry.tab(A, vec![2]));
        assert_eq!(registry.tab(A, vec![1]), one);
        assert_eq!(registry.find_tab(two), Some((A, vec![2])));
        registry.keep_tabs(&[one]);
        assert_eq!(registry.find_tab(two), None);
        assert!(registry.tab(A, vec![2]) > two);
    }
}
