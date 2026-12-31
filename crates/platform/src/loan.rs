use vereda_domain::Point;

/// O ponteiro da pessoa, emprestado por um gesto que só ele consegue fazer.
///
/// O backend anota onde ele estava, faz o gesto e o devolve. Se a pessoa moveu o mouse
/// nesse meio-tempo, o movimento dela conta: volta para onde ela o teria levado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Loan {
    home: Point,
    left: Point,
}

impl Loan {
    /// `home` é onde o ponteiro está antes do gesto.
    pub fn new(home: Point) -> Self {
        Self { home, left: home }
    }

    /// O gesto levou o ponteiro até `to`.
    pub fn moved(&mut self, to: Point) {
        self.left = to;
    }

    /// `false` se nada chegou a sair do lugar.
    pub fn is_out(&self) -> bool {
        self.left != self.home
    }

    pub fn home(&self) -> Point {
        self.home
    }

    /// O último lugar a que o gesto levou o ponteiro.
    pub fn last(&self) -> Point {
        self.left
    }

    /// `true` se o ponteiro em `now` já chegou ao alvo.
    ///
    /// O sistema pode aplicar o movimento depois de aceitar o envio. Devolver antes disso
    /// contaria o próprio gesto como movimento da pessoa e erraria o lugar.
    pub fn has_arrived(&self, now: Point) -> bool {
        distance(now, self.left) < distance(now, self.home)
    }

    /// Para onde devolver, com o ponteiro agora em `now`.
    pub fn back(&self, now: Point) -> Point {
        let along = |home: i32, left: i32, now: i32| home.saturating_add(now.saturating_sub(left));
        Point {
            x: along(self.home.x, self.left.x, now.x),
            y: along(self.home.y, self.left.y, now.y),
        }
    }
}

fn distance(a: Point, b: Point) -> i64 {
    let axis = |a: i32, b: i32| (i64::from(a) - i64::from(b)).abs();
    axis(a.x, b.x) + axis(a.y, b.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Point = Point { x: 100, y: 200 };
    const TARGET: Point = Point { x: 900, y: 40 };

    #[test]
    fn volta_ao_lugar_exato_de_onde_saiu() {
        let mut loan = Loan::new(HOME);
        assert!(!loan.is_out());
        loan.moved(TARGET);
        assert!(loan.is_out());
        assert_eq!(loan.back(TARGET), HOME);
    }

    /// Aconteceu de verdade: o ponteiro ainda estava em casa e foi devolvido ao lado.
    #[test]
    fn enquanto_o_movimento_nao_chega_nao_ha_o_que_devolver() {
        let mut loan = Loan::new(HOME);
        loan.moved(TARGET);
        assert!(!loan.has_arrived(HOME));
        assert!(!loan.has_arrived(Point { x: 103, y: 198 }));
        assert!(loan.has_arrived(TARGET));
        assert!(loan.has_arrived(Point { x: 907, y: 37 }));
    }

    #[test]
    fn o_que_a_pessoa_moveu_no_meio_do_gesto_nao_se_perde() {
        let mut loan = Loan::new(HOME);
        loan.moved(TARGET);
        let now = Point { x: 907, y: 37 };
        assert_eq!(loan.back(now), Point { x: 107, y: 197 });
    }
}
