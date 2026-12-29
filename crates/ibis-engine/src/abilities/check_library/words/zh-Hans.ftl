check-library-title = { home-check-library }
check-library-help = 比较最近引用的版本，检查此文献库中的标识符、姓名和可免费获取的副本。
check-library-identifiers = 正在检查 DOI 和 ISBN…
check-library-names = 正在向 ORCID 查询更完整的姓名…
check-library-free-copy = “{ $title }”的免费副本
check-library-twice-keys = “{ $title }”在此文献库中不止一条：{ $keys }
check-library-checked = { $changes ->
    [0] 没有建议的更改
   *[other] 有 { $changes } 项更改待检查
}，{ $findings ->
    [0] { $part ->
        [0] 未发现其他问题。
       *[other] 在已检查的部分中未发现其他问题。
    }
   *[other] 另有 { $findings } 个问题。
}
check-library-never = 尚未检查
check-library-today = { $part ->
    [0] 今天已检查
   *[other] 今天已检查一部分
}
check-library-days = { $part ->
    [0] { $count ->
       *[other] { $count } 天前已检查
    }
   *[other] { $count ->
       *[other] { $count } 天前已检查一部分
    }
}
