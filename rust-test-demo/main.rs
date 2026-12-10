fn total(numbers: &[u32]) -> u64 {
    numbers.iter().map(|&number| u64::from(number)).sum()
}

fn main() {
    let numbers = [1, 2, 3, 4, 5];
    println!("数字：{numbers:?}");
    println!("合计：{}", total(&numbers));
}

#[cfg(test)]
mod tests {
    use super::total;

    #[test]
    fn adds_numbers() {
        assert_eq!(total(&[1, 2, 3, 4, 5]), 15);
    }

    #[test]
    fn empty_list_totals_zero() {
        assert_eq!(total(&[]), 0);
    }
}
