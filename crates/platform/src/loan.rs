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

    /// Para onde devolver, com o ponteiro agora em `now`.
    pub fn back(&self, now: Point) -> Point {
        let along = |home: i32, left: i32, now: i32| home.saturating_add(now.saturating_sub(left));
        Point {
            x: along(self.home.x, self.left.x, now.x),
            y: along(self.home.y, self.left.y, now.y),
        }
    }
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

    #[test]
    fn o_que_a_pessoa_moveu_no_meio_do_gesto_nao_se_perde() {
        let mut loan = Loan::new(HOME);
        loan.moved(TARGET);
        let now = Point { x: 907, y: 37 };
        assert_eq!(loan.back(now), Point { x: 107, y: 197 });
    }
}
