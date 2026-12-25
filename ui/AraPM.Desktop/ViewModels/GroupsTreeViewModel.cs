using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Input;
using AraPM.Desktop.Core;
using AraPM.Desktop.Core.Ui;

namespace AraPM.Desktop.ViewModels;

/// Узел дерева групп. Title - данные из хранилища, НО для корневого узла
/// показывается локализованный заголовок («Root» / «Корневая папка») -
/// так всегда: в древе есть Root при любых данных и языке.
/// Коллекция Children мутируется только в UI-потоке (Rebuild вызывается
/// из MainViewModel после возврата с UI-контекста).
public sealed class GroupTreeNode : ViewModelBase
{
    private readonly string _storedTitle;

    public GroupTreeNode(uint id, uint pid, string title, bool isRoot = false, bool synthetic = false)
    {
        Id = id;
        Pid = pid;
        _storedTitle = title;
        IsRoot = isRoot;
        IsSynthetic = synthetic;
    }

    public uint Id { get; }
    public uint Pid { get; }

    /// Корень: переименование/удаление запрещены (только «Создать»).
    public bool IsRoot { get; }

    /// Синтетический корень (хранилище ещё не содержит узлов) - узел в
    /// древе виден всегда; создание группы/записи под ним возможно
    /// (хранилище создаётся в памяти), переименование/удаление - нет.
    public bool IsSynthetic { get; }

    /// Отображаемый заголовок: локализация для корня, хранённый - для остальных.
    public string Title => IsRoot ? Localizer.T("tree.root_title") : _storedTitle;

    public ObservableCollection<GroupTreeNode> Children { get; } = new();

    /// При смене языка перерисовать заголовок (вызывается из RefreshLocalized).
    public void RefreshLocalized() => Raise(nameof(Title));

    public override string ToString() => Title;
}

/// Дерево групп хранилища.
///
/// Гарантии:
///  - в древе ВСЕГДА есть корневой узел (IsRoot): из хранилища, если оно
///    содержит группы, иначе синтетический (Id = 1 = ROOT_GROUP_ID);
///  - контекстное меню группы (собирается UiBuilder'ом по [UiButton]):
///    «Создать группу» - всегда; «Переименовать»/«Удалить» - только
///    для некорневых узлов (CanExecute по SelectedNode);
///  - выбранный узел - SelectedNode; MainWindow при SelectionChanged
///    вызывает MainViewModel.SelectGroupAsync(node).
public sealed class GroupsTreeViewModel : ViewModelBase
{
    private GroupTreeNode? _selectedNode;

    public GroupsTreeViewModel(
        Func<GroupTreeNode, Task>? createGroup,
        Func<GroupTreeNode, Task>? renameGroup,
        Func<GroupTreeNode, Task>? removeGroup)
    {
        var createGroup1 = createGroup;
        var renameGroup1 = renameGroup;
        var removeGroup1 = removeGroup;

        CreateGroupCommand = new AsyncRelayCommand(
            _ => createGroup1?.Invoke(SelectedNode ?? SyntheticRoot()) ?? Task.CompletedTask,
            _ => SelectedNode != null);
        RenameGroupCommand = new AsyncRelayCommand(
            _ => renameGroup1?.Invoke(SelectedNode!) ?? Task.CompletedTask,
            _ => SelectedNode is { IsRoot: false });
        RemoveGroupCommand = new AsyncRelayCommand(
            _ => removeGroup1?.Invoke(SelectedNode!) ?? Task.CompletedTask,
            _ => SelectedNode is { IsRoot: false });
    }

    public ObservableCollection<GroupTreeNode> RootNodes { get; } = new();

    public GroupTreeNode? SelectedNode
    {
        get => _selectedNode;
        set
        {
            if (SetProperty(ref _selectedNode, value))
            {
                Raise(nameof(SelectedNode));
                RaiseContextMenuAvailability();
            }
        }
    }

    // Конкретные типы (не ICommand) - чтобы поднимать CanExecuteChanged
    // при смене выбора; UiBuilder читает их как ICommand.
    [UiButton("ctx.create_group", Menu = "tree", Order = 1)]
    public AsyncRelayCommand CreateGroupCommand { get; }

    [UiButton("ctx.rename_group", Menu = "tree", Order = 2)]
    public AsyncRelayCommand RenameGroupCommand { get; }

    [UiButton("ctx.delete_group", Menu = "tree", Order = 3)]
    public AsyncRelayCommand RemoveGroupCommand { get; }

    /// Полная перестройка дерева из списка групп (вызывается в UI-потоке).
    /// pid == 0 (или отсутствующий родитель) => корневой уровень.
    /// Если хранилище не содержит ни одной группы - синтетический корень,
    /// чтобы Root в древе видел всегда.
    public void Rebuild(IReadOnlyList<GroupDto> groups)
    {
        RootNodes.Clear();

        var byId = new Dictionary<uint, GroupTreeNode>();
        foreach (var g in groups)
        {
            byId[g.Id] = new GroupTreeNode(g.Id, g.Pid, g.Title, isRoot: g.Pid == 0);
        }

        var roots = new List<GroupTreeNode>();
        foreach (var g in groups)
        {
            var node = byId[g.Id];
            // Родитель существует, не сам себе и не null => вложенная группа.
            if (g.Pid != 0 && byId.TryGetValue(g.Pid, out var parent) && !ReferenceEquals(parent, node))
            {
                parent.Children.Add(node);
            }
            else
            {
                roots.Add(node);
            }
        }

        SortRecursive(roots);
        foreach (var root in roots.OrderBy(n => n.Title, StringComparer.CurrentCulture))
        {
            RootNodes.Add(root);
        }

        // Гарантия: корень есть всегда (даже без хранилища/групп).
        if (roots.Count == 0)
        {
            RootNodes.Add(new GroupTreeNode(RootGroupId, 0, "", isRoot: true, synthetic: true));
        }
    }

    /// Id корневого узла в хранилище (ROOT_GROUP_ID из ara-core).
    public const uint RootGroupId = 1;

    /// Синтетический корень для команд, когда выбора ещё нет.
    private static GroupTreeNode SyntheticRoot() =>
        new(RootGroupId, 0, "", isRoot: true, synthetic: true);

    private static void SortRecursive(IReadOnlyList<GroupTreeNode> nodes)
    {
        // Сортировка вставками допустима для маленьких деревьев.
        foreach (var node in nodes)
        {
            var sorted = node.Children.OrderBy(c => c.Title, StringComparer.CurrentCulture).ToList();
            node.Children.Clear();
            foreach (var child in sorted)
            {
                node.Children.Add(child);
            }
            SortRecursive(node.Children);
        }
    }

    /// Поиск узла по Id (после Rebuild старые ссылки невалидны).
    public static GroupTreeNode? FindById(IReadOnlyCollection<GroupTreeNode> roots, uint id)
    {
        foreach (var node in roots)
        {
            if (node.Id == id)
            {
                return node;
            }
            var found = FindById(node.Children, id);
            if (found != null)
            {
                return found;
            }
        }
        return null;
    }

    /// При смене языка - перерисовать заголовки узлов.
    public void RefreshLocalized()
    {
        foreach (var node in AllNodes(RootNodes))
        {
            node.RefreshLocalized();
        }
        RaiseContextMenuAvailability();
    }

    private void RaiseContextMenuAvailability()
    {
        CreateGroupCommand.RaiseCanExecuteChanged();
        RenameGroupCommand.RaiseCanExecuteChanged();
        RemoveGroupCommand.RaiseCanExecuteChanged();
    }

    private static IEnumerable<GroupTreeNode> AllNodes(IReadOnlyCollection<GroupTreeNode> roots)
    {
        foreach (var node in roots)
        {
            yield return node;
            foreach (var child in AllNodes(node.Children))
            {
                yield return child;
            }
        }
    }
}
