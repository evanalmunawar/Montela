import 'package:flutter/material.dart';

import 'projects_page.dart';

void main() => runApp(const MontelaApp());

class MontelaApp extends StatelessWidget {
  const MontelaApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Montela',
      debugShowCheckedModeBanner: false,
      theme: ThemeData(
        colorScheme: ColorScheme.fromSeed(seedColor: const Color(0xFF7C5CFF), brightness: Brightness.dark),
      ),
      home: const ProjectsPage(),
    );
  }
}
